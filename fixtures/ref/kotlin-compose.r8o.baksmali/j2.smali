.class public final Lj2;
.super Ljava/lang/Object;
.source "r8-map-id-51b7c2a698360ed2c7c4ff0c103159230dddd74318da3a5b414e75911d2d71d2"

# interfaces
.implements Ljava/lang/Iterable;
.implements Lb3;


# static fields
.field public static final d:Lj2;


# instance fields
.field public final a:I

.field public final b:I

.field public final c:I


# direct methods
.method static constructor <clinit>()V
    .registers 3

    .line 1
    new-instance v0, Lj2;

    .line 2
    .line 3
    const/4 v1, 0x1

    .line 4
    const/4 v2, 0x0

    .line 5
    invoke-direct {v0, v1, v2, v1}, Lj2;-><init>(III)V

    .line 6
    .line 7
    .line 8
    sput-object v0, Lj2;->d:Lj2;

    .line 9
    .line 10
    return-void
.end method

.method public constructor <init>(III)V
    .registers 6

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 2
    .line 3
    .line 4
    if-eqz p3, :cond_a

    .line 5
    .line 6
    const/high16 v0, -0x80000000

    .line 7
    .line 8
    if-eq p3, v0, :cond_9

    .line 9
    .line 10
    iput p1, p0, Lj2;->a:I

    .line 11
    .line 12
    if-lez p3, :cond_3

    .line 13
    .line 14
    if-ge p1, p2, :cond_7

    .line 15
    .line 16
    rem-int v0, p2, p3

    .line 17
    .line 18
    if-gez v0, :cond_0

    .line 19
    .line 20
    add-int/2addr v0, p3

    .line 21
    :cond_0
    rem-int/2addr p1, p3

    .line 22
    if-gez p1, :cond_1

    .line 23
    .line 24
    add-int/2addr p1, p3

    .line 25
    :cond_1
    sub-int/2addr v0, p1

    .line 26
    rem-int/2addr v0, p3

    .line 27
    if-gez v0, :cond_2

    .line 28
    .line 29
    add-int/2addr v0, p3

    .line 30
    :cond_2
    sub-int/2addr p2, v0

    .line 31
    goto :goto_0

    .line 32
    :cond_3
    if-gez p3, :cond_8

    .line 33
    .line 34
    if-le p1, p2, :cond_7

    .line 35
    .line 36
    neg-int v0, p3

    .line 37
    rem-int/2addr p1, v0

    .line 38
    if-gez p1, :cond_4

    .line 39
    .line 40
    add-int/2addr p1, v0

    .line 41
    :cond_4
    rem-int v1, p2, v0

    .line 42
    .line 43
    if-gez v1, :cond_5

    .line 44
    .line 45
    add-int/2addr v1, v0

    .line 46
    :cond_5
    sub-int/2addr p1, v1

    .line 47
    rem-int/2addr p1, v0

    .line 48
    if-gez p1, :cond_6

    .line 49
    .line 50
    add-int/2addr p1, v0

    .line 51
    :cond_6
    add-int/2addr p2, p1

    .line 52
    :cond_7
    :goto_0
    iput p2, p0, Lj2;->b:I

    .line 53
    .line 54
    iput p3, p0, Lj2;->c:I

    .line 55
    .line 56
    return-void

    .line 57
    :cond_8
    new-instance p0, Ljava/lang/IllegalArgumentException;

    .line 58
    .line 59
    const-string p1, "Step is zero."

    .line 60
    .line 61
    invoke-direct {p0, p1}, Ljava/lang/IllegalArgumentException;-><init>(Ljava/lang/String;)V

    .line 62
    .line 63
    .line 64
    throw p0

    .line 65
    :cond_9
    new-instance p0, Ljava/lang/IllegalArgumentException;

    .line 66
    .line 67
    const-string p1, "Step must be greater than Int.MIN_VALUE to avoid overflow on negation."

    .line 68
    .line 69
    invoke-direct {p0, p1}, Ljava/lang/IllegalArgumentException;-><init>(Ljava/lang/String;)V

    .line 70
    .line 71
    .line 72
    throw p0

    .line 73
    :cond_a
    new-instance p0, Ljava/lang/IllegalArgumentException;

    .line 74
    .line 75
    const-string p1, "Step must be non-zero."

    .line 76
    .line 77
    invoke-direct {p0, p1}, Ljava/lang/IllegalArgumentException;-><init>(Ljava/lang/String;)V

    .line 78
    .line 79
    .line 80
    throw p0
.end method


# virtual methods
.method public final equals(Ljava/lang/Object;)Z
    .registers 4

    .line 1
    instance-of v0, p1, Lj2;

    .line 2
    .line 3
    if-eqz v0, :cond_2

    .line 4
    .line 5
    invoke-virtual {p0}, Lj2;->isEmpty()Z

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
    check-cast v0, Lj2;

    .line 13
    .line 14
    invoke-virtual {v0}, Lj2;->isEmpty()Z

    .line 15
    .line 16
    .line 17
    move-result v0

    .line 18
    if-nez v0, :cond_1

    .line 19
    .line 20
    :cond_0
    check-cast p1, Lj2;

    .line 21
    .line 22
    iget v0, p1, Lj2;->a:I

    .line 23
    .line 24
    iget v1, p0, Lj2;->a:I

    .line 25
    .line 26
    if-ne v1, v0, :cond_2

    .line 27
    .line 28
    iget p0, p0, Lj2;->b:I

    .line 29
    .line 30
    iget p1, p1, Lj2;->b:I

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
    invoke-virtual {p0}, Lj2;->isEmpty()Z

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
    iget v0, p0, Lj2;->a:I

    .line 10
    .line 11
    mul-int/lit8 v0, v0, 0x1f

    .line 12
    .line 13
    iget p0, p0, Lj2;->b:I

    .line 14
    .line 15
    add-int/2addr v0, p0

    .line 16
    return v0
.end method

.method public final isEmpty()Z
    .registers 2

    .line 1
    iget v0, p0, Lj2;->a:I

    .line 2
    .line 3
    iget p0, p0, Lj2;->b:I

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
    new-instance v0, Li2;

    .line 2
    .line 3
    iget v1, p0, Lj2;->b:I

    .line 4
    .line 5
    iget v2, p0, Lj2;->c:I

    .line 6
    .line 7
    iget p0, p0, Lj2;->a:I

    .line 8
    .line 9
    invoke-direct {v0, p0, v1, v2}, Li2;-><init>(III)V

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
    iget v1, p0, Lj2;->a:I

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
    iget p0, p0, Lj2;->b:I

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
