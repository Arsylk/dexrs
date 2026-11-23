.class public final Ln;
.super Ljava/lang/Object;
.source "r8-map-id-03acfafefbaefb024c94fb850b742db7c871d9a572e7e3befad1345d131be326"

# interfaces
.implements Ljava/lang/Iterable;


# static fields
.field public static final d:Ln;


# instance fields
.field public final a:I

.field public final b:I

.field public final c:I


# direct methods
.method static constructor <clinit>()V
    .registers 3

    .line 1
    new-instance v0, Ln;

    .line 2
    .line 3
    const/4 v1, 0x1

    .line 4
    const/4 v2, 0x0

    .line 5
    invoke-direct {v0, v1, v2, v1}, Ln;-><init>(III)V

    .line 6
    .line 7
    .line 8
    sput-object v0, Ln;->d:Ln;

    .line 9
    .line 10
    return-void
.end method

.method public constructor <init>(III)V
    .registers 6

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    if-eqz p3, :cond_a

    const/high16 v0, -0x80000000

    if-eq p3, v0, :cond_9

    .line 2
    iput p1, p0, Ln;->a:I

    if-lez p3, :cond_3

    if-ge p1, p2, :cond_7

    .line 3
    rem-int v0, p2, p3

    if-gez v0, :cond_0

    add-int/2addr v0, p3

    :cond_0
    rem-int/2addr p1, p3

    if-gez p1, :cond_1

    add-int/2addr p1, p3

    :cond_1
    sub-int/2addr v0, p1

    rem-int/2addr v0, p3

    if-gez v0, :cond_2

    add-int/2addr v0, p3

    :cond_2
    sub-int/2addr p2, v0

    goto :goto_0

    :cond_3
    if-gez p3, :cond_8

    if-le p1, p2, :cond_7

    neg-int v0, p3

    .line 4
    rem-int/2addr p1, v0

    if-gez p1, :cond_4

    add-int/2addr p1, v0

    :cond_4
    rem-int v1, p2, v0

    if-gez v1, :cond_5

    add-int/2addr v1, v0

    :cond_5
    sub-int/2addr p1, v1

    rem-int/2addr p1, v0

    if-gez p1, :cond_6

    add-int/2addr p1, v0

    :cond_6
    add-int/2addr p2, p1

    .line 5
    :cond_7
    :goto_0
    iput p2, p0, Ln;->b:I

    .line 6
    iput p3, p0, Ln;->c:I

    return-void

    .line 7
    :cond_8
    new-instance p0, Ljava/lang/IllegalArgumentException;

    const-string p1, "Step is zero."

    invoke-direct {p0, p1}, Ljava/lang/IllegalArgumentException;-><init>(Ljava/lang/String;)V

    throw p0

    .line 8
    :cond_9
    new-instance p0, Ljava/lang/IllegalArgumentException;

    const-string p1, "Step must be greater than Int.MIN_VALUE to avoid overflow on negation."

    invoke-direct {p0, p1}, Ljava/lang/IllegalArgumentException;-><init>(Ljava/lang/String;)V

    throw p0

    .line 9
    :cond_a
    new-instance p0, Ljava/lang/IllegalArgumentException;

    const-string p1, "Step must be non-zero."

    invoke-direct {p0, p1}, Ljava/lang/IllegalArgumentException;-><init>(Ljava/lang/String;)V

    throw p0
.end method


# virtual methods
.method public final equals(Ljava/lang/Object;)Z
    .registers 4

    .line 1
    instance-of v0, p1, Ln;

    .line 2
    .line 3
    if-eqz v0, :cond_2

    .line 4
    .line 5
    invoke-virtual {p0}, Ln;->isEmpty()Z

    .line 6
    .line 7
    .line 8
    move-result v0

    .line 9
    if-eqz v0, :cond_0

    .line 10
    .line 11
    move-object v0, p1

    .line 12
    check-cast v0, Ln;

    .line 13
    .line 14
    invoke-virtual {v0}, Ln;->isEmpty()Z

    .line 15
    .line 16
    .line 17
    move-result v0

    .line 18
    if-nez v0, :cond_1

    .line 19
    .line 20
    :cond_0
    check-cast p1, Ln;

    .line 21
    .line 22
    iget v0, p1, Ln;->a:I

    .line 23
    .line 24
    iget v1, p0, Ln;->a:I

    .line 25
    .line 26
    if-ne v1, v0, :cond_2

    .line 27
    .line 28
    iget p0, p0, Ln;->b:I

    .line 29
    .line 30
    iget p1, p1, Ln;->b:I

    .line 31
    .line 32
    if-ne p0, p1, :cond_2

    .line 33
    .line 34
    :cond_1
    const/4 p0, 0x1

    .line 35
    return p0

    .line 36
    :cond_2
    const/4 p0, 0x0

    .line 37
    return p0
.end method

.method public final hashCode()I
    .registers 2

    .line 1
    invoke-virtual {p0}, Ln;->isEmpty()Z

    .line 2
    .line 3
    .line 4
    move-result v0

    .line 5
    if-eqz v0, :cond_0

    .line 6
    .line 7
    const/4 p0, -0x1

    .line 8
    return p0

    .line 9
    :cond_0
    iget v0, p0, Ln;->a:I

    .line 10
    .line 11
    mul-int/lit8 v0, v0, 0x1f

    .line 12
    .line 13
    iget p0, p0, Ln;->b:I

    .line 14
    .line 15
    add-int/2addr v0, p0

    .line 16
    return v0
.end method

.method public final isEmpty()Z
    .registers 2

    .line 1
    iget v0, p0, Ln;->a:I

    .line 2
    .line 3
    iget p0, p0, Ln;->b:I

    .line 4
    .line 5
    if-le v0, p0, :cond_0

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

.method public final iterator()Ljava/util/Iterator;
    .registers 4

    .line 1
    new-instance v0, Lm;

    .line 2
    .line 3
    iget v1, p0, Ln;->b:I

    .line 4
    .line 5
    iget v2, p0, Ln;->c:I

    .line 6
    .line 7
    iget p0, p0, Ln;->a:I

    .line 8
    .line 9
    invoke-direct {v0, p0, v1, v2}, Lm;-><init>(III)V

    .line 10
    .line 11
    .line 12
    return-object v0
.end method

.method public final toString()Ljava/lang/String;
    .registers 3

    .line 1
    new-instance v0, Ljava/lang/StringBuilder;

    .line 2
    .line 3
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V

    .line 4
    .line 5
    .line 6
    iget v1, p0, Ln;->a:I

    .line 7
    .line 8
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 9
    .line 10
    .line 11
    const-string v1, ".."

    .line 12
    .line 13
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 14
    .line 15
    .line 16
    iget p0, p0, Ln;->b:I

    .line 17
    .line 18
    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 19
    .line 20
    .line 21
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 22
    .line 23
    .line 24
    move-result-object p0

    .line 25
    return-object p0
.end method
