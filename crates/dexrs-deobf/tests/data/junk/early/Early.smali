.class public final Lj/Early;
.super Lj/EarlyBase;

# $o: <clinit>'s prefix stores the odd constant 1 before any read there, and every later
# store adds 2. But r() may run during Early's initialisation (from EarlyBase.<clinit>) and
# read the default 0 before that store, so the store's parity may not replace the initial
# one: no parity invariant, and $o is not classified (it is parity-tested, so not junk).
# $q is the same counter in j/Late, whose initialisation runs no reader: odd at every read.

.field private static $o:I

.method static constructor <clinit>()V
    .registers 1
    const/4 v0, 0x1
    sput v0, Lj/Early;->$o:I
    return-void
.end method

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Lj/EarlyBase;-><init>()V
    return-void
.end method

.method public static r()I
    .registers 2
    sget v0, Lj/Early;->$o:I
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
    sget v0, Lj/Early;->$o:I
    add-int/lit8 v0, v0, 0x2
    sput v0, Lj/Early;->$o:I
    return-void
.end method
