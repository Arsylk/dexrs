.class public final Lf0;
.super Lu7;
.source "r8-map-id-d7e70f5f5328aa3d107365cfdb4ad048c82b029c680380c58b027c143902cb4c"


# instance fields
.field public final g:Ls;

.field public final synthetic h:Ljava/util/concurrent/atomic/AtomicReferenceArray;


# direct methods
.method public constructor <init>(JLf0;Ls;I)V
    .registers 6

    .line 1
    invoke-direct {p0, p1, p2, p3, p5}, Lu7;-><init>(JLf0;I)V

    .line 2
    .line 3
    .line 4
    iput-object p4, p0, Lf0;->g:Ls;

    .line 5
    .line 6
    new-instance p1, Ljava/util/concurrent/atomic/AtomicReferenceArray;

    .line 7
    .line 8
    sget p2, Lu;->b:I

    .line 9
    .line 10
    shl-int/lit8 p2, p2, 0x1

    .line 11
    .line 12
    invoke-direct {p1, p2}, Ljava/util/concurrent/atomic/AtomicReferenceArray;-><init>(I)V

    .line 13
    .line 14
    .line 15
    iput-object p1, p0, Lf0;->h:Ljava/util/concurrent/atomic/AtomicReferenceArray;

    .line 16
    .line 17
    return-void
.end method


# virtual methods
.method public final g()I
    .registers 1

    .line 1
    sget p0, Lu;->b:I

    .line 2
    .line 3
    return p0
.end method

.method public final h(ILl1;)V
    .registers 7

    .line 1
    sget p2, Lu;->b:I

    .line 2
    .line 3
    if-lt p1, p2, :cond_0

    .line 4
    .line 5
    const/4 v0, 0x1

    .line 6
    goto :goto_0

    .line 7
    :cond_0
    const/4 v0, 0x0

    .line 8
    :goto_0
    if-eqz v0, :cond_1

    .line 9
    .line 10
    sub-int/2addr p1, p2

    .line 11
    :cond_1
    shl-int/lit8 p2, p1, 0x1

    .line 12
    .line 13
    iget-object v1, p0, Lf0;->h:Ljava/util/concurrent/atomic/AtomicReferenceArray;

    .line 14
    .line 15
    invoke-virtual {v1, p2}, Ljava/util/concurrent/atomic/AtomicReferenceArray;->get(I)Ljava/lang/Object;

    .line 16
    .line 17
    .line 18
    :cond_2
    invoke-virtual {p0, p1}, Lf0;->l(I)Ljava/lang/Object;

    .line 19
    .line 20
    .line 21
    move-result-object p2

    .line 22
    instance-of v1, p2, Ld9;

    .line 23
    .line 24
    iget-object v2, p0, Lf0;->g:Ls;

    .line 25
    .line 26
    const/4 v3, 0x0

    .line 27
    if-nez v1, :cond_4

    .line 28
    .line 29
    instance-of v1, p2, Le9;

    .line 30
    .line 31
    if-nez v1, :cond_4

    .line 32
    .line 33
    sget-object v1, Lu;->j:Lp2;

    .line 34
    .line 35
    if-eq p2, v1, :cond_3

    .line 36
    .line 37
    sget-object v1, Lu;->k:Lp2;

    .line 38
    .line 39
    if-eq p2, v1, :cond_3

    .line 40
    .line 41
    sget-object v1, Lu;->g:Lp2;

    .line 42
    .line 43
    if-eq p2, v1, :cond_2

    .line 44
    .line 45
    sget-object v1, Lu;->f:Lp2;

    .line 46
    .line 47
    if-eq p2, v1, :cond_2

    .line 48
    .line 49
    sget-object p0, Lu;->i:Lp2;

    .line 50
    .line 51
    if-eq p2, p0, :cond_6

    .line 52
    .line 53
    sget-object p0, Lu;->d:Lp2;

    .line 54
    .line 55
    if-eq p2, p0, :cond_6

    .line 56
    .line 57
    sget-object p0, Lu;->l:Lp2;

    .line 58
    .line 59
    if-eq p2, p0, :cond_6

    .line 60
    .line 61
    const-string p0, "unexpected state: "

    .line 62
    .line 63
    invoke-static {p0, p2}, Lq;->d(Ljava/lang/String;Ljava/lang/Object;)V

    .line 64
    .line 65
    .line 66
    return-void

    .line 67
    :cond_3
    invoke-virtual {p0, p1, v3}, Lf0;->n(ILjava/lang/Object;)V

    .line 68
    .line 69
    .line 70
    if-eqz v0, :cond_6

    .line 71
    .line 72
    invoke-virtual {v2}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 73
    .line 74
    .line 75
    return-void

    .line 76
    :cond_4
    if-eqz v0, :cond_5

    .line 77
    .line 78
    sget-object v1, Lu;->j:Lp2;

    .line 79
    .line 80
    goto :goto_1

    .line 81
    :cond_5
    sget-object v1, Lu;->k:Lp2;

    .line 82
    .line 83
    :goto_1
    invoke-virtual {p0, p1, p2, v1}, Lf0;->k(ILjava/lang/Object;Ljava/lang/Object;)Z

    .line 84
    .line 85
    .line 86
    move-result p2

    .line 87
    if-eqz p2, :cond_2

    .line 88
    .line 89
    invoke-virtual {p0, p1, v3}, Lf0;->n(ILjava/lang/Object;)V

    .line 90
    .line 91
    .line 92
    xor-int/lit8 p2, v0, 0x1

    .line 93
    .line 94
    invoke-virtual {p0, p1, p2}, Lf0;->m(IZ)V

    .line 95
    .line 96
    .line 97
    if-eqz v0, :cond_6

    .line 98
    .line 99
    invoke-virtual {v2}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 100
    .line 101
    .line 102
    :cond_6
    return-void
.end method

.method public final k(ILjava/lang/Object;Ljava/lang/Object;)Z
    .registers 7

    .line 1
    const/4 v0, 0x1

    .line 2
    shl-int/2addr p1, v0

    .line 3
    add-int/2addr p1, v0

    .line 4
    :cond_0
    iget-object v1, p0, Lf0;->h:Ljava/util/concurrent/atomic/AtomicReferenceArray;

    .line 5
    .line 6
    invoke-virtual {v1, p1, p2, p3}, Ljava/util/concurrent/atomic/AtomicReferenceArray;->compareAndSet(ILjava/lang/Object;Ljava/lang/Object;)Z

    .line 7
    .line 8
    .line 9
    move-result v2

    .line 10
    if-eqz v2, :cond_1

    .line 11
    .line 12
    return v0

    .line 13
    :cond_1
    invoke-virtual {v1, p1}, Ljava/util/concurrent/atomic/AtomicReferenceArray;->get(I)Ljava/lang/Object;

    .line 14
    .line 15
    .line 16
    move-result-object v1

    .line 17
    if-eq v1, p2, :cond_0

    .line 18
    .line 19
    const/4 p0, 0x0

    .line 20
    return p0
.end method

.method public final l(I)Ljava/lang/Object;
    .registers 2

    .line 1
    shl-int/lit8 p1, p1, 0x1

    .line 2
    .line 3
    add-int/lit8 p1, p1, 0x1

    .line 4
    .line 5
    iget-object p0, p0, Lf0;->h:Ljava/util/concurrent/atomic/AtomicReferenceArray;

    .line 6
    .line 7
    invoke-virtual {p0, p1}, Ljava/util/concurrent/atomic/AtomicReferenceArray;->get(I)Ljava/lang/Object;

    .line 8
    .line 9
    .line 10
    move-result-object p0

    .line 11
    return-object p0
.end method

.method public final m(IZ)V
    .registers 23

    .line 1
    move-object/from16 v0, p0

    .line 2
    .line 3
    if-eqz p2, :cond_7

    .line 4
    .line 5
    iget-object v2, v0, Lf0;->g:Ls;

    .line 6
    .line 7
    invoke-virtual {v2}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 8
    .line 9
    .line 10
    sget v1, Lu;->b:I

    .line 11
    .line 12
    int-to-long v3, v1

    .line 13
    iget-wide v5, v0, Lu7;->d:J

    .line 14
    .line 15
    mul-long/2addr v5, v3

    .line 16
    move/from16 v1, p1

    .line 17
    .line 18
    int-to-long v3, v1

    .line 19
    add-long/2addr v5, v3

    .line 20
    sget-wide v9, Ls;->l:J

    .line 21
    .line 22
    invoke-virtual {v2}, Ls;->u()Z

    .line 23
    .line 24
    .line 25
    move-result v1

    .line 26
    if-nez v1, :cond_7

    .line 27
    .line 28
    :cond_0
    invoke-virtual {v2}, Ls;->g()J

    .line 29
    .line 30
    .line 31
    move-result-wide v3

    .line 32
    cmp-long v1, v3, v5

    .line 33
    .line 34
    if-lez v1, :cond_0

    .line 35
    .line 36
    sget v1, Lu;->c:I

    .line 37
    .line 38
    const/4 v11, 0x0

    .line 39
    move v3, v11

    .line 40
    :goto_0
    const-wide v12, 0x3fffffffffffffffL    # 1.9999999999999998

    .line 41
    .line 42
    .line 43
    .line 44
    .line 45
    if-ge v3, v1, :cond_2

    .line 46
    .line 47
    invoke-virtual {v2}, Ls;->g()J

    .line 48
    .line 49
    .line 50
    move-result-wide v4

    .line 51
    sget-object v6, Li;->a:Lsun/misc/Unsafe;

    .line 52
    .line 53
    invoke-virtual {v6, v2, v9, v10}, Lsun/misc/Unsafe;->getLongVolatile(Ljava/lang/Object;J)J

    .line 54
    .line 55
    .line 56
    move-result-wide v6

    .line 57
    and-long/2addr v6, v12

    .line 58
    cmp-long v6, v4, v6

    .line 59
    .line 60
    if-nez v6, :cond_1

    .line 61
    .line 62
    invoke-virtual {v2}, Ls;->g()J

    .line 63
    .line 64
    .line 65
    move-result-wide v6

    .line 66
    cmp-long v4, v4, v6

    .line 67
    .line 68
    if-eqz v4, :cond_7

    .line 69
    .line 70
    :cond_1
    add-int/lit8 v3, v3, 0x1

    .line 71
    .line 72
    goto :goto_0

    .line 73
    :cond_2
    sget-object v1, Li;->a:Lsun/misc/Unsafe;

    .line 74
    .line 75
    invoke-virtual {v1, v2, v9, v10}, Lsun/misc/Unsafe;->getLongVolatile(Ljava/lang/Object;J)J

    .line 76
    .line 77
    .line 78
    move-result-wide v5

    .line 79
    and-long v3, v5, v12

    .line 80
    .line 81
    const-wide/high16 v14, 0x4000000000000000L    # 2.0

    .line 82
    .line 83
    add-long v7, v14, v3

    .line 84
    .line 85
    sget-wide v3, Ls;->l:J

    .line 86
    .line 87
    invoke-virtual/range {v1 .. v8}, Lsun/misc/Unsafe;->compareAndSwapLong(Ljava/lang/Object;JJJ)Z

    .line 88
    .line 89
    .line 90
    move-result v1

    .line 91
    if-eqz v1, :cond_2

    .line 92
    .line 93
    :cond_3
    :goto_1
    invoke-virtual {v2}, Ls;->g()J

    .line 94
    .line 95
    .line 96
    move-result-wide v3

    .line 97
    sget-object v1, Li;->a:Lsun/misc/Unsafe;

    .line 98
    .line 99
    invoke-virtual {v1, v2, v9, v10}, Lsun/misc/Unsafe;->getLongVolatile(Ljava/lang/Object;J)J

    .line 100
    .line 101
    .line 102
    move-result-wide v5

    .line 103
    and-long v7, v5, v12

    .line 104
    .line 105
    and-long v16, v5, v14

    .line 106
    .line 107
    const-wide/16 v18, 0x0

    .line 108
    .line 109
    cmp-long v16, v16, v18

    .line 110
    .line 111
    if-eqz v16, :cond_4

    .line 112
    .line 113
    const/16 v16, 0x1

    .line 114
    .line 115
    goto :goto_2

    .line 116
    :cond_4
    move/from16 v16, v11

    .line 117
    .line 118
    :goto_2
    cmp-long v17, v3, v7

    .line 119
    .line 120
    if-nez v17, :cond_6

    .line 121
    .line 122
    invoke-virtual {v2}, Ls;->g()J

    .line 123
    .line 124
    .line 125
    move-result-wide v17

    .line 126
    cmp-long v3, v3, v17

    .line 127
    .line 128
    if-nez v3, :cond_6

    .line 129
    .line 130
    :cond_5
    sget-object v1, Li;->a:Lsun/misc/Unsafe;

    .line 131
    .line 132
    invoke-virtual {v1, v2, v9, v10}, Lsun/misc/Unsafe;->getLongVolatile(Ljava/lang/Object;J)J

    .line 133
    .line 134
    .line 135
    move-result-wide v5

    .line 136
    and-long v7, v5, v12

    .line 137
    .line 138
    sget-wide v3, Ls;->l:J

    .line 139
    .line 140
    invoke-virtual/range {v1 .. v8}, Lsun/misc/Unsafe;->compareAndSwapLong(Ljava/lang/Object;JJJ)Z

    .line 141
    .line 142
    .line 143
    move-result v1

    .line 144
    if-eqz v1, :cond_5

    .line 145
    .line 146
    goto :goto_3

    .line 147
    :cond_6
    if-nez v16, :cond_3

    .line 148
    .line 149
    add-long/2addr v7, v14

    .line 150
    sget-wide v3, Ls;->l:J

    .line 151
    .line 152
    invoke-virtual/range {v1 .. v8}, Lsun/misc/Unsafe;->compareAndSwapLong(Ljava/lang/Object;JJJ)Z

    .line 153
    .line 154
    .line 155
    goto :goto_1

    .line 156
    :cond_7
    :goto_3
    invoke-virtual {v0}, Lu7;->i()V

    .line 157
    .line 158
    .line 159
    return-void
.end method

.method public final n(ILjava/lang/Object;)V
    .registers 3

    .line 1
    shl-int/lit8 p1, p1, 0x1

    .line 2
    .line 3
    iget-object p0, p0, Lf0;->h:Ljava/util/concurrent/atomic/AtomicReferenceArray;

    .line 4
    .line 5
    invoke-virtual {p0, p1, p2}, Ljava/util/concurrent/atomic/AtomicReferenceArray;->set(ILjava/lang/Object;)V

    .line 6
    .line 7
    .line 8
    return-void
.end method

.method public final o(ILp2;)V
    .registers 3

    .line 1
    shl-int/lit8 p1, p1, 0x1

    .line 2
    .line 3
    add-int/lit8 p1, p1, 0x1

    .line 4
    .line 5
    iget-object p0, p0, Lf0;->h:Ljava/util/concurrent/atomic/AtomicReferenceArray;

    .line 6
    .line 7
    invoke-virtual {p0, p1, p2}, Ljava/util/concurrent/atomic/AtomicReferenceArray;->set(ILjava/lang/Object;)V

    .line 8
    .line 9
    .line 10
    return-void
.end method
