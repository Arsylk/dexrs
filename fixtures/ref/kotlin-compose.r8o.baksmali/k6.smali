.class public final Lk6;
.super Ljava/lang/Object;
.source "r8-map-id-51b7c2a698360ed2c7c4ff0c103159230dddd74318da3a5b414e75911d2d71d2"


# instance fields
.field public a:I

.field public b:[I

.field public c:[I

.field public d:[I

.field public e:I


# virtual methods
.method public final a(I)I
    .registers 9

    .line 1
    iget v0, p0, Lk6;->a:I

    .line 2
    .line 3
    add-int/lit8 v0, v0, 0x1

    .line 4
    .line 5
    iget-object v1, p0, Lk6;->b:[I

    .line 6
    .line 7
    array-length v2, v1

    .line 8
    const/16 v3, 0xe

    .line 9
    .line 10
    const/4 v4, 0x0

    .line 11
    if-le v0, v2, :cond_0

    .line 12
    .line 13
    shl-int/lit8 v2, v2, 0x1

    .line 14
    .line 15
    new-array v0, v2, [I

    .line 16
    .line 17
    new-array v2, v2, [I

    .line 18
    .line 19
    invoke-static {v1, v0, v4, v3}, Li;->p([I[III)V

    .line 20
    .line 21
    .line 22
    iget-object v1, p0, Lk6;->c:[I

    .line 23
    .line 24
    invoke-static {v1, v2, v4, v3}, Li;->p([I[III)V

    .line 25
    .line 26
    .line 27
    iput-object v0, p0, Lk6;->b:[I

    .line 28
    .line 29
    iput-object v2, p0, Lk6;->c:[I

    .line 30
    .line 31
    :cond_0
    iget v0, p0, Lk6;->a:I

    .line 32
    .line 33
    add-int/lit8 v1, v0, 0x1

    .line 34
    .line 35
    iput v1, p0, Lk6;->a:I

    .line 36
    .line 37
    iget-object v1, p0, Lk6;->d:[I

    .line 38
    .line 39
    array-length v2, v1

    .line 40
    iget v5, p0, Lk6;->e:I

    .line 41
    .line 42
    if-lt v5, v2, :cond_2

    .line 43
    .line 44
    shl-int/lit8 v2, v2, 0x1

    .line 45
    .line 46
    new-array v1, v2, [I

    .line 47
    .line 48
    move v5, v4

    .line 49
    :goto_0
    if-ge v5, v2, :cond_1

    .line 50
    .line 51
    add-int/lit8 v6, v5, 0x1

    .line 52
    .line 53
    aput v6, v1, v5

    .line 54
    .line 55
    move v5, v6

    .line 56
    goto :goto_0

    .line 57
    :cond_1
    iget-object v2, p0, Lk6;->d:[I

    .line 58
    .line 59
    invoke-static {v2, v1, v4, v3}, Li;->p([I[III)V

    .line 60
    .line 61
    .line 62
    iput-object v1, p0, Lk6;->d:[I

    .line 63
    .line 64
    :cond_2
    move-object v2, v1

    .line 65
    iget v3, p0, Lk6;->e:I

    .line 66
    .line 67
    aget v1, v1, v3

    .line 68
    .line 69
    iput v1, p0, Lk6;->e:I

    .line 70
    .line 71
    iget-object v1, p0, Lk6;->b:[I

    .line 72
    .line 73
    aput p1, v1, v0

    .line 74
    .line 75
    iget-object p1, p0, Lk6;->c:[I

    .line 76
    .line 77
    aput v3, p1, v0

    .line 78
    .line 79
    aput v0, v2, v3

    .line 80
    .line 81
    aget p1, v1, v0

    .line 82
    .line 83
    :goto_1
    if-lez v0, :cond_3

    .line 84
    .line 85
    add-int/lit8 v2, v0, 0x1

    .line 86
    .line 87
    shr-int/lit8 v2, v2, 0x1

    .line 88
    .line 89
    add-int/lit8 v2, v2, -0x1

    .line 90
    .line 91
    aget v4, v1, v2

    .line 92
    .line 93
    if-le v4, p1, :cond_3

    .line 94
    .line 95
    invoke-virtual {p0, v2, v0}, Lk6;->b(II)V

    .line 96
    .line 97
    .line 98
    move v0, v2

    .line 99
    goto :goto_1

    .line 100
    :cond_3
    return v3
.end method

.method public final b(II)V
    .registers 7

    .line 1
    iget-object v0, p0, Lk6;->b:[I

    .line 2
    .line 3
    iget-object v1, p0, Lk6;->c:[I

    .line 4
    .line 5
    iget-object p0, p0, Lk6;->d:[I

    .line 6
    .line 7
    aget v2, v0, p1

    .line 8
    .line 9
    aget v3, v0, p2

    .line 10
    .line 11
    aput v3, v0, p1

    .line 12
    .line 13
    aput v2, v0, p2

    .line 14
    .line 15
    aget v0, v1, p1

    .line 16
    .line 17
    aget v2, v1, p2

    .line 18
    .line 19
    aput v2, v1, p1

    .line 20
    .line 21
    aput v0, v1, p2

    .line 22
    .line 23
    aget v0, v1, p1

    .line 24
    .line 25
    aput p1, p0, v0

    .line 26
    .line 27
    aget p1, v1, p2

    .line 28
    .line 29
    aput p2, p0, p1

    .line 30
    .line 31
    return-void
.end method
