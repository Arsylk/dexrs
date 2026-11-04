.class public final synthetic Lfx/smali/misc/Misc;
.super Ljava/lang/Object;
.source "Misc.smali"

# interfaces
.implements Lfx/smali/misc/Iface;


# annotations
.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lfx/smali/misc/Inner;
    }
.end annotation

.annotation build Lfx/smali/misc/BuildTime;
    value = 0x2a
.end annotation

.annotation runtime Lfx/smali/misc/Every;
    b = -0x1t
    c = '\u4e2d'
    d = -2.5
    empty = {}
    enumValue = .enum Lfx/smali/misc/Color;->GREEN:Lfx/smali/misc/Color;
    enums = {
        .enum Lfx/smali/misc/Color;->RED:Lfx/smali/misc/Color;,
        .enum Lfx/smali/misc/Color;->BLUE:Lfx/smali/misc/Color;
    }
    f = 1.5f
    field = Lfx/smali/misc/Misc;->sInt:I
    handle = invoke-static@Lfx/smali/misc/Misc;->plain(I)I
    handleField = static-get@Lfx/smali/misc/Misc;->sInt:I
    i = -0x80000000
    ints = {
        0x1,
        0x2,
        0x3
    }
    l = 0x7fffffffffffffffL
    method = Lfx/smali/misc/Misc;->plain(I)I
    nested = {
        {
            0x1t
        },
        {
            0x2t,
            0x3t
        }
    }
    nothing = null
    proto = (ILjava/lang/String;)V
    s = 0x7fffs
    str = "value \u0000 \ud83d\ude00"
    strings = {
        "a",
        "",
        "\u0000"
    }
    sub = .subannotation Lfx/smali/misc/Inner;
        ids = {
            0x9
        }
        name = "inner"
    .end subannotation
    subs = {
        .subannotation Lfx/smali/misc/Inner;
            name = "first"
        .end subannotation,
        .subannotation Lfx/smali/misc/Inner;
            ids = {
                -0x1,
                0x7fffffff
            }
        .end subannotation
    }
    type = [Lfx/smali/misc/Misc;
    typePrim = I
    typeVoid = V
    types = {
        Ljava/lang/String;,
        [I,
        Lfx/smali/misc/Misc;
    }
    z = true
.end annotation


# static fields
.field public static final sAfterGap:I = 0x7

.field public static final sBool:Z = true

.field public static final sByte:B = -0x80t

.field public static final sChar:C = '\uffff'

.field public static final sDouble:D = 2.5

.field public static final sFloat:F = -1.5f

.field public static final sInt:I = -0x80000000

.field public static final sLong:J = 0x7fffffffffffffffL

.field public static final sNull:Ljava/lang/Object; = null

.field public static final sShort:S = 0x7fffs

.field public static final sString:Ljava/lang/String; = "init\u0000\u4e2d"

.field public static final sType:Ljava/lang/Class; = Lfx/smali/misc/Misc;

.field public static sUninitialised:I

.field public static sZeroInt:I

.field public static sZeroLong:J

.field public static volatile sv:Ljava/lang/Object;


# instance fields
.field public annotated:I
    .annotation runtime Lfx/smali/misc/Inner;
        name = "field"
    .end annotation
.end field

.field protected final f:J

.field synthetic this$0:Ljava/lang/Object;

.field private volatile transient vt:I


# direct methods
.method public constructor <init>()V
    .registers 3

    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    const-wide/16 v0, 0x0

    iput-wide v0, p0, Lfx/smali/misc/Misc;->f:J

    return-void
.end method

.method public static native nat()V
.end method

.method public static plain(I)I
    .registers 1

    return p0
.end method

.method public static strictfp strict(D)D
    .registers 2

    return-wide p0
.end method

.method public static varargs variadic([I)I
    .registers 2

    array-length v0, p0

    return v0
.end method


# virtual methods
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
    .annotation system Ldalvik/annotation/Throws;
        value = {
            Ljava/io/IOException;,
            Ljava/lang/InterruptedException;
        }
    .end annotation

    .annotation runtime Lfx/smali/misc/Inner;
        ids = {
            0x1,
            0x2
        }
        name = "method"
    .end annotation

    return-void
.end method

.method public call(I)I
    .registers 2

    return p1
.end method

.method public declared-synchronized locked()V
    .registers 1

    return-void
.end method

.method public bridge synthetic plainBridge(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 2

    check-cast p1, Ljava/lang/Integer;

    return-object p1
.end method
