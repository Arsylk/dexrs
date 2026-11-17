.class public final Lsg/Box;
.super Ljava/lang/Object;

# static final Box I = new Box(new int[] {1, 2, 3}, "key", 5); its constructor calls the
# construction-only mix() on this, which adds 10 to t[0].

.field static final I:Lsg/Box;
.field final t:[I
.field final k:Ljava/lang/String;
.field n:I
.field m:I

.method static constructor <clinit>()V
    .registers 4
    const/4 v0, 0x3
    new-array v0, v0, [I
    fill-array-data v0, :data
    new-instance v1, Lsg/Box;
    const-string v2, "key"
    const/4 v3, 0x5
    invoke-direct {v1, v0, v2, v3}, Lsg/Box;-><init>([ILjava/lang/String;I)V
    sput-object v1, Lsg/Box;->I:Lsg/Box;
    return-void
    :data
    .array-data 4
        0x1 0x2 0x3
    .end array-data
.end method

.method constructor <init>([ILjava/lang/String;I)V
    .registers 4
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    iput-object p1, p0, Lsg/Box;->t:[I
    iput-object p2, p0, Lsg/Box;->k:Ljava/lang/String;
    iput p3, p0, Lsg/Box;->n:I
    invoke-direct {p0}, Lsg/Box;->mix()V
    return-void
.end method

.method private mix()V
    .registers 4
    iget-object v0, p0, Lsg/Box;->t:[I
    const/4 v1, 0x0
    aget v2, v0, v1
    add-int/lit8 v2, v2, 0xa
    aput v2, v0, v1
    return-void
.end method

.method public static f(I)I
    .registers 3
    sget-object v0, Lsg/Box;->I:Lsg/Box;
    iget-object v1, v0, Lsg/Box;->t:[I
    aget v1, v1, p0
    iget v0, v0, Lsg/Box;->n:I
    add-int/2addr v0, v1
    return v0
.end method

# Two reads of the frozen array are one array, as in the original.
.method public static same()Z
    .registers 3
    sget-object v0, Lsg/Box;->I:Lsg/Box;
    iget-object v1, v0, Lsg/Box;->t:[I
    sget-object v0, Lsg/Box;->I:Lsg/Box;
    iget-object v2, v0, Lsg/Box;->t:[I
    if-ne v1, v2, :no
    const/4 v0, 0x1
    return v0
    :no
    const/4 v0, 0x0
    return v0
.end method

.method public static key()Ljava/lang/String;
    .registers 1
    sget-object v0, Lsg/Box;->I:Lsg/Box;
    iget-object v0, v0, Lsg/Box;->k:Ljava/lang/String;
    return-object v0
.end method

# m is never stored: it reads as its default.
.method public static m()I
    .registers 1
    sget-object v0, Lsg/Box;->I:Lsg/Box;
    iget v0, v0, Lsg/Box;->m:I
    return v0
.end method
