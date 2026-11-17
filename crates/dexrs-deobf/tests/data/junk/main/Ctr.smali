.class public final Lj/Ctr;
.super Ljava/lang/Object;

# $b stays odd and $a even (every update adds an odd constant to the other); $c and $d are
# written only from each other through arithmetic and never tested: junk.

.field private static $a:I
.field private static $b:I
.field private static $c:I
.field private static $d:I
.field private static $l:I

.method static constructor <clinit>()V
    .registers 1
    const/4 v0, 0x0
    sput v0, Lj/Ctr;->$a:I
    const/4 v0, 0x1
    sput v0, Lj/Ctr;->$b:I
    return-void
.end method

# The opaque predicate: p = $b + 63 is even, so the odd branch never runs.
.method public static decode(I)I
    .registers 4
    sget v0, Lj/Ctr;->$b:I
    add-int/lit8 v0, v0, 0x3f
    rem-int/lit16 v1, v0, 0x80
    sput v1, Lj/Ctr;->$a:I
    rem-int/lit8 v1, v0, 0x2
    if-eqz v1, :even
    const/4 v2, -0x1
    return v2
    :even
    sget v0, Lj/Ctr;->$a:I
    add-int/lit8 v0, v0, 0x6f
    rem-int/lit16 v0, v0, 0x80
    sput v0, Lj/Ctr;->$b:I
    mul-int/lit8 v2, p0, 0x2
    return v2
.end method

# A parity test through x & 1, which the evaluator decides from the parity alone.
.method public static parity(I)I
    .registers 3
    sget v0, Lj/Ctr;->$b:I
    and-int/lit8 v1, v0, 0x1
    if-eqz v1, :even
    add-int/lit8 v2, p0, 0x7
    return v2
    :even
    const/4 v2, 0x0
    return v2
.end method

.method public static step(I)I
    .registers 3
    sget v0, Lj/Ctr;->$d:I
    add-int/lit8 v0, v0, 0x5
    rem-int/lit8 v0, v0, 0x7
    sput v0, Lj/Ctr;->$c:I
    sget v1, Lj/Ctr;->$c:I
    mul-int/lit8 v1, v1, 0x3
    sput v1, Lj/Ctr;->$d:I
    add-int/lit8 v0, p0, 0x1
    return v0
.end method

# A store into a junk static the evaluator skips (and the cleaned IR keeps, §7.2).
.method public static bump(I)I
    .registers 2
    const/4 v0, 0x3
    sput v0, Lj/Ctr;->$c:I
    add-int/lit8 v0, p0, 0x2
    return v0
.end method

# A loop-carried counter: the phi joins both parities, so $l has none, but it is never
# observed or tested: junk.
.method public static loop(I)V
    .registers 3
    sget v0, Lj/Ctr;->$l:I
    const/4 v1, 0x0
    :head
    if-ge v1, p0, :done
    add-int/lit8 v0, v0, 0x1
    add-int/lit8 v1, v1, 0x1
    goto :head
    :done
    sput v0, Lj/Ctr;->$l:I
    return-void
.end method
