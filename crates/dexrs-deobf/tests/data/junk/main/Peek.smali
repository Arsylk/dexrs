.class public final Lj/Peek;
.super Ljava/lang/Object;

# Negative sites: each static is observed, broken, public, or flows into an observed one.

.field private static $e:I
.field private static $f:I
.field private static $g:I
.field public static $h:I
.field private static $i:I
.field private static $k:I
.field private static $m:I
.field private static $n:I

.method static constructor <clinit>()V
    .registers 1
    const/4 v0, 0x1
    sput v0, Lj/Peek;->$g:I
    return-void
.end method

.method public static touch()V
    .registers 1
    const/4 v0, 0x1
    sput v0, Lj/Peek;->$e:I
    sput v0, Lj/Peek;->$f:I
    sput v0, Lj/Peek;->$i:I
    sput v0, Lj/Peek;->$k:I
    sput v0, Lj/Peek;->$m:I
    sput v0, Lj/Peek;->$n:I
    return-void
.end method

# $e's exact value escapes.
.method public static peek()I
    .registers 1
    sget v0, Lj/Peek;->$e:I
    return v0
.end method

# $f decides whether the division throws.
.method public static div(I)I
    .registers 3
    sget v0, Lj/Peek;->$f:I
    div-int v1, p0, v0
    return v1
.end method

# $g is parity-tested, and bumpG stores an even value into it although it starts odd.
.method public static broken()I
    .registers 3
    sget v0, Lj/Peek;->$g:I
    add-int/lit8 v0, v0, 0x3f
    rem-int/lit8 v1, v0, 0x2
    if-eqz v1, :e
    const/4 v2, 0x0
    return v2
    :e
    const/4 v2, 0x1
    return v2
.end method

.method public static bumpG()V
    .registers 1
    const/4 v0, 0x2
    sput v0, Lj/Peek;->$g:I
    return-void
.end method

# $h is not private.
.method public static pub()V
    .registers 1
    sget v0, Lj/Peek;->$h:I
    add-int/lit8 v0, v0, 0x1
    sput v0, Lj/Peek;->$h:I
    return-void
.end method

# $i reaches a call.
.method public static call()Ljava/lang/Integer;
    .registers 1
    sget v0, Lj/Peek;->$i:I
    invoke-static {v0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;
    move-result-object v0
    return-object v0
.end method

# $k flows into $e, which is observed.
.method public static flow()V
    .registers 1
    sget v0, Lj/Peek;->$k:I
    sput v0, Lj/Peek;->$e:I
    return-void
.end method

# $m is compared with another value (no parity test): observed.
.method public static cmp(I)Z
    .registers 3
    sget v0, Lj/Peek;->$m:I
    if-ne v0, p0, :no
    const/4 v1, 0x1
    return v1
    :no
    const/4 v1, 0x0
    return v1
.end method

# $n is an array index.
.method public static index([I)I
    .registers 3
    sget v0, Lj/Peek;->$n:I
    aget v1, p0, v0
    return v1
.end method
