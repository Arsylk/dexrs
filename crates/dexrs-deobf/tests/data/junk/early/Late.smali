.class public final Lj/Late;
.super Ljava/lang/Object;

# The positive control of j/Early: the same counter, with no reader that may run during the
# initialisation. <clinit>'s store of 1 replaces the default's parity: odd at every read.

.field private static $q:I

.method static constructor <clinit>()V
    .registers 1
    const/4 v0, 0x1
    sput v0, Lj/Late;->$q:I
    return-void
.end method

.method public static r()I
    .registers 2
    sget v0, Lj/Late;->$q:I
    and-int/lit8 v1, v0, 0x1
    if-eqz v1, :even
    const/4 v1, 0x7
    return v1
    :even
    const/4 v1, 0x0
    return v1
.end method

.method public static bump()V
    .registers 1
    sget v0, Lj/Late;->$q:I
    add-int/lit8 v0, v0, 0x2
    sput v0, Lj/Late;->$q:I
    return-void
.end method
