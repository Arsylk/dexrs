.class public final Lj/Konst;
.super Ljava/lang/Object;

# K is a constant (<clinit>'s only store, 3) that flows only into the counter $c: parity-only
# and odd, but its value is recorded (§4.6), so it is not classified and its reads keep
# folding to 3. $c (stored 1, then $c + K + 1) stays odd: its proof uses K's parity.

.field private static K:I
.field private static $c:I

.method static constructor <clinit>()V
    .registers 1
    const/4 v0, 0x3
    sput v0, Lj/Konst;->K:I
    const/4 v0, 0x1
    sput v0, Lj/Konst;->$c:I
    return-void
.end method

.method public static step()V
    .registers 2
    sget v0, Lj/Konst;->$c:I
    sget v1, Lj/Konst;->K:I
    add-int v0, v0, v1
    add-int/lit8 v0, v0, 0x1
    sput v0, Lj/Konst;->$c:I
    return-void
.end method

.method public static test()I
    .registers 2
    sget v0, Lj/Konst;->$c:I
    and-int/lit8 v1, v0, 0x1
    if-eqz v1, :even
    const/4 v1, 0x7
    return v1
    :even
    const/4 v1, 0x0
    return v1
.end method
