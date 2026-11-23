.class public final Lc2;
.super Ljava/lang/Object;
.source "r8-map-id-cfa12b1cfa6a89a702474cfdabc2d0b684279175217082a2835bd280ff9faaa4"

# interfaces
.implements Ljava/util/Iterator;
.implements Lb3;


# instance fields
.field public final a:Lf6;

.field public final b:I

.field public c:I

.field public final d:I


# direct methods
.method public constructor <init>(Lf6;II)V
    .registers 4

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 2
    .line 3
    .line 4
    iput-object p1, p0, Lc2;->a:Lf6;

    .line 5
    .line 6
    iput p3, p0, Lc2;->b:I

    .line 7
    .line 8
    iput p2, p0, Lc2;->c:I

    .line 9
    .line 10
    iget p2, p1, Lf6;->g:I

    .line 11
    .line 12
    iput p2, p0, Lc2;->d:I

    .line 13
    .line 14
    iget-boolean p0, p1, Lf6;->f:Z

    .line 15
    .line 16
    if-nez p0, :cond_0

    .line 17
    .line 18
    return-void

    .line 19
    :cond_0
    new-instance p0, Ljava/util/ConcurrentModificationException;

    .line 20
    .line 21
    invoke-direct {p0}, Ljava/util/ConcurrentModificationException;-><init>()V

    .line 22
    .line 23
    .line 24
    throw p0
.end method


# virtual methods
.method public final hasNext()Z
    .registers 2

    .line 1
    iget v0, p0, Lc2;->c:I

    .line 2
    .line 3
    iget p0, p0, Lc2;->b:I

    .line 4
    .line 5
    if-ge v0, p0, :cond_0

    .line 6
    .line 7
    const/4 p0, 0x1

    .line 8
    return p0

    .line 9
    :cond_0
    const/4 p0, 0x0

    .line 10
    return p0
.end method

.method public final next()Ljava/lang/Object;
    .registers 6

    .line 1
    iget-object v0, p0, Lc2;->a:Lf6;

    .line 2
    .line 3
    iget v1, v0, Lf6;->g:I

    .line 4
    .line 5
    iget v2, p0, Lc2;->d:I

    .line 6
    .line 7
    if-ne v1, v2, :cond_0

    .line 8
    .line 9
    iget v1, p0, Lc2;->c:I

    .line 10
    .line 11
    iget-object v3, v0, Lf6;->a:[I

    .line 12
    .line 13
    mul-int/lit8 v4, v1, 0x5

    .line 14
    .line 15
    add-int/lit8 v4, v4, 0x3

    .line 16
    .line 17
    aget v3, v3, v4

    .line 18
    .line 19
    add-int/2addr v3, v1

    .line 20
    iput v3, p0, Lc2;->c:I

    .line 21
    .line 22
    new-instance p0, Lg6;

    .line 23
    .line 24
    invoke-direct {p0, v0, v1, v2}, Lg6;-><init>(Lf6;II)V

    .line 25
    .line 26
    .line 27
    return-object p0

    .line 28
    :cond_0
    new-instance p0, Ljava/util/ConcurrentModificationException;

    .line 29
    .line 30
    invoke-direct {p0}, Ljava/util/ConcurrentModificationException;-><init>()V

    .line 31
    .line 32
    .line 33
    throw p0
.end method

.method public final remove()V
    .registers 2

    .line 1
    new-instance p0, Ljava/lang/UnsupportedOperationException;

    .line 2
    .line 3
    const-string v0, "Operation is not supported for read-only collection"

    .line 4
    .line 5
    invoke-direct {p0, v0}, Ljava/lang/UnsupportedOperationException;-><init>(Ljava/lang/String;)V

    .line 6
    .line 7
    .line 8
    throw p0
.end method
