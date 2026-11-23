.class public final Lw3;
.super Ljava/lang/Object;
.source "r8-map-id-cfa12b1cfa6a89a702474cfdabc2d0b684279175217082a2835bd280ff9faaa4"

# interfaces
.implements Ljava/util/Set;
.implements Lb3;


# instance fields
.field public final synthetic a:Lx3;

.field public final synthetic b:Lx3;


# direct methods
.method public constructor <init>(Lx3;)V
    .registers 2

    .line 1
    iput-object p1, p0, Lw3;->b:Lx3;

    .line 2
    .line 3
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 4
    .line 5
    .line 6
    iput-object p1, p0, Lw3;->a:Lx3;

    .line 7
    .line 8
    return-void
.end method


# virtual methods
.method public final add(Ljava/lang/Object;)Z
    .registers 2

    .line 1
    iget-object p0, p0, Lw3;->b:Lx3;

    .line 2
    .line 3
    invoke-virtual {p0, p1}, Lx3;->a(Ljava/lang/Object;)Z

    .line 4
    .line 5
    .line 6
    move-result p0

    .line 7
    return p0
.end method

.method public final addAll(Ljava/util/Collection;)Z
    .registers 6

    .line 1
    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 2
    .line 3
    .line 4
    iget-object p0, p0, Lw3;->b:Lx3;

    .line 5
    .line 6
    iget v0, p0, Lx3;->d:I

    .line 7
    .line 8
    invoke-interface {p1}, Ljava/lang/Iterable;->iterator()Ljava/util/Iterator;

    .line 9
    .line 10
    .line 11
    move-result-object p1

    .line 12
    :goto_0
    invoke-interface {p1}, Ljava/util/Iterator;->hasNext()Z

    .line 13
    .line 14
    .line 15
    move-result v1

    .line 16
    if-eqz v1, :cond_0

    .line 17
    .line 18
    invoke-interface {p1}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    .line 19
    .line 20
    .line 21
    move-result-object v1

    .line 22
    invoke-virtual {p0, v1}, Lx3;->d(Ljava/lang/Object;)I

    .line 23
    .line 24
    .line 25
    move-result v2

    .line 26
    iget-object v3, p0, Lx3;->b:[Ljava/lang/Object;

    .line 27
    .line 28
    aput-object v1, v3, v2

    .line 29
    .line 30
    goto :goto_0

    .line 31
    :cond_0
    iget p0, p0, Lx3;->d:I

    .line 32
    .line 33
    if-eq v0, p0, :cond_1

    .line 34
    .line 35
    const/4 p0, 0x1

    .line 36
    return p0

    .line 37
    :cond_1
    const/4 p0, 0x0

    .line 38
    return p0
.end method

.method public final clear()V
    .registers 1

    .line 1
    iget-object p0, p0, Lw3;->b:Lx3;

    .line 2
    .line 3
    invoke-virtual {p0}, Lx3;->b()V

    .line 4
    .line 5
    .line 6
    return-void
.end method

.method public final contains(Ljava/lang/Object;)Z
    .registers 2

    .line 1
    iget-object p0, p0, Lw3;->a:Lx3;

    .line 2
    .line 3
    invoke-virtual {p0, p1}, Lx3;->c(Ljava/lang/Object;)Z

    .line 4
    .line 5
    .line 6
    move-result p0

    .line 7
    return p0
.end method

.method public final containsAll(Ljava/util/Collection;)Z
    .registers 4

    .line 1
    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 2
    .line 3
    .line 4
    invoke-interface {p1}, Ljava/lang/Iterable;->iterator()Ljava/util/Iterator;

    .line 5
    .line 6
    .line 7
    move-result-object p1

    .line 8
    :cond_0
    invoke-interface {p1}, Ljava/util/Iterator;->hasNext()Z

    .line 9
    .line 10
    .line 11
    move-result v0

    .line 12
    if-eqz v0, :cond_1

    .line 13
    .line 14
    invoke-interface {p1}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    .line 15
    .line 16
    .line 17
    move-result-object v0

    .line 18
    iget-object v1, p0, Lw3;->a:Lx3;

    .line 19
    .line 20
    invoke-virtual {v1, v0}, Lx3;->c(Ljava/lang/Object;)Z

    .line 21
    .line 22
    .line 23
    move-result v0

    .line 24
    if-nez v0, :cond_0

    .line 25
    .line 26
    const/4 p0, 0x0

    .line 27
    return p0

    .line 28
    :cond_1
    const/4 p0, 0x1

    .line 29
    return p0
.end method

.method public final isEmpty()Z
    .registers 1

    .line 1
    iget-object p0, p0, Lw3;->a:Lx3;

    .line 2
    .line 3
    invoke-virtual {p0}, Lx3;->g()Z

    .line 4
    .line 5
    .line 6
    move-result p0

    .line 7
    return p0
.end method

.method public final iterator()Ljava/util/Iterator;
    .registers 2

    .line 1
    new-instance v0, Lv3;

    .line 2
    .line 3
    iget-object p0, p0, Lw3;->b:Lx3;

    .line 4
    .line 5
    invoke-direct {v0, p0}, Lv3;-><init>(Lx3;)V

    .line 6
    .line 7
    .line 8
    return-object v0
.end method

.method public final remove(Ljava/lang/Object;)Z
    .registers 2

    .line 1
    iget-object p0, p0, Lw3;->b:Lx3;

    .line 2
    .line 3
    invoke-virtual {p0, p1}, Lx3;->i(Ljava/lang/Object;)Z

    .line 4
    .line 5
    .line 6
    move-result p0

    .line 7
    return p0
.end method

.method public final removeAll(Ljava/util/Collection;)Z
    .registers 20

    .line 1
    invoke-virtual/range {p1 .. p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 2
    .line 3
    .line 4
    move-object/from16 v0, p0

    .line 5
    .line 6
    iget-object v0, v0, Lw3;->b:Lx3;

    .line 7
    .line 8
    iget v1, v0, Lx3;->d:I

    .line 9
    .line 10
    invoke-interface/range {p1 .. p1}, Ljava/util/Collection;->iterator()Ljava/util/Iterator;

    .line 11
    .line 12
    .line 13
    move-result-object v2

    .line 14
    :cond_0
    :goto_0
    invoke-interface {v2}, Ljava/util/Iterator;->hasNext()Z

    .line 15
    .line 16
    .line 17
    move-result v3

    .line 18
    const/4 v4, 0x1

    .line 19
    const/4 v5, 0x0

    .line 20
    if-eqz v3, :cond_5

    .line 21
    .line 22
    invoke-interface {v2}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    .line 23
    .line 24
    .line 25
    move-result-object v3

    .line 26
    if-eqz v3, :cond_1

    .line 27
    .line 28
    invoke-virtual {v3}, Ljava/lang/Object;->hashCode()I

    .line 29
    .line 30
    .line 31
    move-result v6

    .line 32
    goto :goto_1

    .line 33
    :cond_1
    move v6, v5

    .line 34
    :goto_1
    const v7, -0x3361d2af    # -8.293031E7f

    .line 35
    .line 36
    .line 37
    mul-int/2addr v6, v7

    .line 38
    shl-int/lit8 v7, v6, 0x10

    .line 39
    .line 40
    xor-int/2addr v6, v7

    .line 41
    and-int/lit8 v7, v6, 0x7f

    .line 42
    .line 43
    iget v8, v0, Lx3;->c:I

    .line 44
    .line 45
    ushr-int/lit8 v6, v6, 0x7

    .line 46
    .line 47
    and-int/2addr v6, v8

    .line 48
    :goto_2
    iget-object v9, v0, Lx3;->a:[J

    .line 49
    .line 50
    shr-int/lit8 v10, v6, 0x3

    .line 51
    .line 52
    and-int/lit8 v11, v6, 0x7

    .line 53
    .line 54
    shl-int/lit8 v11, v11, 0x3

    .line 55
    .line 56
    aget-wide v12, v9, v10

    .line 57
    .line 58
    ushr-long/2addr v12, v11

    .line 59
    add-int/2addr v10, v4

    .line 60
    aget-wide v14, v9, v10

    .line 61
    .line 62
    rsub-int/lit8 v9, v11, 0x40

    .line 63
    .line 64
    shl-long/2addr v14, v9

    .line 65
    int-to-long v9, v11

    .line 66
    neg-long v9, v9

    .line 67
    const/16 v11, 0x3f

    .line 68
    .line 69
    shr-long/2addr v9, v11

    .line 70
    and-long/2addr v14, v9

    .line 71
    or-long/2addr v12, v14

    .line 72
    int-to-long v9, v7

    .line 73
    const-wide v14, 0x101010101010101L

    .line 74
    .line 75
    .line 76
    .line 77
    .line 78
    mul-long/2addr v9, v14

    .line 79
    xor-long/2addr v9, v12

    .line 80
    sub-long v14, v9, v14

    .line 81
    .line 82
    not-long v9, v9

    .line 83
    and-long/2addr v14, v9

    .line 84
    const-wide v9, -0x7f7f7f7f7f7f7f80L    # -2.937446524422997E-306

    .line 85
    .line 86
    .line 87
    .line 88
    .line 89
    and-long/2addr v14, v9

    .line 90
    :goto_3
    const-wide/16 v16, 0x0

    .line 91
    .line 92
    cmp-long v11, v14, v16

    .line 93
    .line 94
    if-eqz v11, :cond_2

    .line 95
    .line 96
    invoke-static {v14, v15}, Ljava/lang/Long;->numberOfTrailingZeros(J)I

    .line 97
    .line 98
    .line 99
    move-result v11

    .line 100
    shr-int/lit8 v11, v11, 0x3

    .line 101
    .line 102
    add-int/2addr v11, v6

    .line 103
    and-int/2addr v11, v8

    .line 104
    move/from16 p0, v4

    .line 105
    .line 106
    iget-object v4, v0, Lx3;->b:[Ljava/lang/Object;

    .line 107
    .line 108
    aget-object v4, v4, v11

    .line 109
    .line 110
    invoke-static {v4, v3}, Lm2;->a(Ljava/lang/Object;Ljava/lang/Object;)Z

    .line 111
    .line 112
    .line 113
    move-result v4

    .line 114
    if-nez v4, :cond_3

    .line 115
    .line 116
    const-wide/16 v16, 0x1

    .line 117
    .line 118
    sub-long v16, v14, v16

    .line 119
    .line 120
    and-long v14, v14, v16

    .line 121
    .line 122
    move/from16 v4, p0

    .line 123
    .line 124
    goto :goto_3

    .line 125
    :cond_2
    move/from16 p0, v4

    .line 126
    .line 127
    not-long v14, v12

    .line 128
    const/4 v4, 0x6

    .line 129
    shl-long/2addr v14, v4

    .line 130
    and-long/2addr v12, v14

    .line 131
    and-long/2addr v12, v9

    .line 132
    cmp-long v4, v12, v16

    .line 133
    .line 134
    if-eqz v4, :cond_4

    .line 135
    .line 136
    const/4 v11, -0x1

    .line 137
    :cond_3
    if-ltz v11, :cond_0

    .line 138
    .line 139
    invoke-virtual {v0, v11}, Lx3;->j(I)V

    .line 140
    .line 141
    .line 142
    goto :goto_0

    .line 143
    :cond_4
    add-int/lit8 v5, v5, 0x8

    .line 144
    .line 145
    add-int/2addr v6, v5

    .line 146
    and-int/2addr v6, v8

    .line 147
    move/from16 v4, p0

    .line 148
    .line 149
    goto :goto_2

    .line 150
    :cond_5
    move/from16 p0, v4

    .line 151
    .line 152
    iget v0, v0, Lx3;->d:I

    .line 153
    .line 154
    if-eq v1, v0, :cond_6

    .line 155
    .line 156
    return p0

    .line 157
    :cond_6
    return v5
.end method

.method public final retainAll(Ljava/util/Collection;)Z
    .registers 16

    .line 1
    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 2
    .line 3
    .line 4
    iget-object p0, p0, Lw3;->b:Lx3;

    .line 5
    .line 6
    iget-object v0, p0, Lx3;->a:[J

    .line 7
    .line 8
    array-length v1, v0

    .line 9
    add-int/lit8 v1, v1, -0x2

    .line 10
    .line 11
    const/4 v2, 0x0

    .line 12
    if-ltz v1, :cond_4

    .line 13
    .line 14
    move v3, v2

    .line 15
    move v4, v3

    .line 16
    :goto_0
    aget-wide v5, v0, v3

    .line 17
    .line 18
    not-long v7, v5

    .line 19
    const/4 v9, 0x7

    .line 20
    shl-long/2addr v7, v9

    .line 21
    and-long/2addr v7, v5

    .line 22
    const-wide v9, -0x7f7f7f7f7f7f7f80L    # -2.937446524422997E-306

    .line 23
    .line 24
    .line 25
    .line 26
    .line 27
    and-long/2addr v7, v9

    .line 28
    cmp-long v7, v7, v9

    .line 29
    .line 30
    if-eqz v7, :cond_2

    .line 31
    .line 32
    sub-int v7, v3, v1

    .line 33
    .line 34
    not-int v7, v7

    .line 35
    ushr-int/lit8 v7, v7, 0x1f

    .line 36
    .line 37
    const/16 v8, 0x8

    .line 38
    .line 39
    rsub-int/lit8 v7, v7, 0x8

    .line 40
    .line 41
    move v9, v2

    .line 42
    :goto_1
    if-ge v9, v7, :cond_1

    .line 43
    .line 44
    const-wide/16 v10, 0xff

    .line 45
    .line 46
    and-long/2addr v10, v5

    .line 47
    const-wide/16 v12, 0x80

    .line 48
    .line 49
    cmp-long v10, v10, v12

    .line 50
    .line 51
    if-gez v10, :cond_0

    .line 52
    .line 53
    shl-int/lit8 v10, v3, 0x3

    .line 54
    .line 55
    add-int/2addr v10, v9

    .line 56
    iget-object v11, p0, Lx3;->b:[Ljava/lang/Object;

    .line 57
    .line 58
    aget-object v11, v11, v10

    .line 59
    .line 60
    invoke-interface {p1, v11}, Ljava/util/Collection;->contains(Ljava/lang/Object;)Z

    .line 61
    .line 62
    .line 63
    move-result v11

    .line 64
    if-nez v11, :cond_0

    .line 65
    .line 66
    invoke-virtual {p0, v10}, Lx3;->j(I)V

    .line 67
    .line 68
    .line 69
    const/4 v4, 0x1

    .line 70
    :cond_0
    shr-long/2addr v5, v8

    .line 71
    add-int/lit8 v9, v9, 0x1

    .line 72
    .line 73
    goto :goto_1

    .line 74
    :cond_1
    if-eq v7, v8, :cond_2

    .line 75
    .line 76
    return v4

    .line 77
    :cond_2
    if-eq v3, v1, :cond_3

    .line 78
    .line 79
    add-int/lit8 v3, v3, 0x1

    .line 80
    .line 81
    goto :goto_0

    .line 82
    :cond_3
    return v4

    .line 83
    :cond_4
    return v2
.end method

.method public final size()I
    .registers 1

    .line 1
    iget-object p0, p0, Lw3;->a:Lx3;

    .line 2
    .line 3
    iget p0, p0, Lx3;->d:I

    .line 4
    .line 5
    return p0
.end method

.method public final toArray()[Ljava/lang/Object;
    .registers 1

    .line 9
    invoke-static {p0}, Lf;->q(Ljava/util/Collection;)[Ljava/lang/Object;

    move-result-object p0

    return-object p0
.end method

.method public final toArray([Ljava/lang/Object;)[Ljava/lang/Object;
    .registers 2

    .line 1
    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 2
    .line 3
    .line 4
    invoke-static {p0, p1}, Lf;->r(Ljava/util/Collection;[Ljava/lang/Object;)[Ljava/lang/Object;

    .line 5
    .line 6
    .line 7
    move-result-object p0

    .line 8
    return-object p0
.end method
