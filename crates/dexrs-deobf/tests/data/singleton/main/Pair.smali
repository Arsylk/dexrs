.class public final Lsg/Pair;
.super Ljava/lang/Object;

# Two singletons of one class: static final Pair A = new Pair(new int[] {1}, 1),
# B = new Pair(new int[] {2}, 2). Each read sees its own object's scalar; the array field t,
# which both objects hold, is readable in neither (the evaluator keeps one copy per field).

.field static final A:Lsg/Pair;
.field static final B:Lsg/Pair;
.field final t:[I
.field final n:I

.method static constructor <clinit>()V
    .registers 4
    const/4 v2, 0x1
    new-array v0, v2, [I
    const/4 v3, 0x0
    aput v2, v0, v3
    new-instance v1, Lsg/Pair;
    invoke-direct {v1, v0, v2}, Lsg/Pair;-><init>([II)V
    sput-object v1, Lsg/Pair;->A:Lsg/Pair;
    const/4 v2, 0x2
    const/4 v3, 0x1
    new-array v0, v3, [I
    const/4 v3, 0x0
    aput v2, v0, v3
    new-instance v1, Lsg/Pair;
    invoke-direct {v1, v0, v2}, Lsg/Pair;-><init>([II)V
    sput-object v1, Lsg/Pair;->B:Lsg/Pair;
    return-void
.end method

.method constructor <init>([II)V
    .registers 3
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    iput-object p1, p0, Lsg/Pair;->t:[I
    iput p2, p0, Lsg/Pair;->n:I
    return-void
.end method

# A.n * 10 + B.n: 12.
.method public static both()I
    .registers 3
    sget-object v0, Lsg/Pair;->A:Lsg/Pair;
    iget v0, v0, Lsg/Pair;->n:I
    mul-int/lit8 v0, v0, 0xa
    sget-object v1, Lsg/Pair;->B:Lsg/Pair;
    iget v1, v1, Lsg/Pair;->n:I
    add-int/2addr v0, v1
    return v0
.end method

# B.n * 10 + A.n: 21.
.method public static swapped()I
    .registers 3
    sget-object v1, Lsg/Pair;->B:Lsg/Pair;
    iget v1, v1, Lsg/Pair;->n:I
    mul-int/lit8 v1, v1, 0xa
    sget-object v0, Lsg/Pair;->A:Lsg/Pair;
    iget v0, v0, Lsg/Pair;->n:I
    add-int/2addr v0, v1
    return v0
.end method

# A.t[0] + B.t[0]: the shared array field is not readable.
.method public static arrays()I
    .registers 3
    sget-object v0, Lsg/Pair;->A:Lsg/Pair;
    iget-object v0, v0, Lsg/Pair;->t:[I
    const/4 v2, 0x0
    aget v0, v0, v2
    sget-object v1, Lsg/Pair;->B:Lsg/Pair;
    iget-object v1, v1, Lsg/Pair;->t:[I
    aget v1, v1, v2
    add-int/2addr v0, v1
    return v0
.end method
