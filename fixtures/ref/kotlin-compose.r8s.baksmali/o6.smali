.class public abstract Lo6;
.super Ljava/lang/Object;
.source "r8-map-id-cfa12b1cfa6a89a702474cfdabc2d0b684279175217082a2835bd280ff9faaa4"


# static fields
.field public static final a:Lk3;

.field public static final b:Ljava/lang/Object;

.field public static c:Lm6;

.field public static d:I

.field public static final e:Lk6;

.field public static final f:Lr6;

.field public static final g:Lo1;

.field public static final h:Ljava/util/concurrent/atomic/AtomicReference;

.field public static final i:Ly3;


# direct methods
.method static constructor <clinit>()V
    .registers 7

    .line 1
    new-instance v0, Lk3;

    .line 2
    .line 3
    invoke-direct {v0}, Lk3;-><init>()V

    .line 4
    .line 5
    .line 6
    sput-object v0, Lo6;->a:Lk3;

    .line 7
    .line 8
    new-instance v0, Ljava/lang/Object;

    .line 9
    .line 10
    invoke-direct {v0}, Ljava/lang/Object;-><init>()V

    .line 11
    .line 12
    .line 13
    sput-object v0, Lo6;->b:Ljava/lang/Object;

    .line 14
    .line 15
    sget-object v0, Lm6;->e:Lm6;

    .line 16
    .line 17
    sput-object v0, Lo6;->c:Lm6;

    .line 18
    .line 19
    const/4 v1, 0x2

    .line 20
    sput v1, Lo6;->d:I

    .line 21
    .line 22
    new-instance v1, Lk6;

    .line 23
    .line 24
    invoke-direct {v1}, Ljava/lang/Object;-><init>()V

    .line 25
    .line 26
    .line 27
    const/16 v2, 0x10

    .line 28
    .line 29
    new-array v3, v2, [I

    .line 30
    .line 31
    iput-object v3, v1, Lk6;->b:[I

    .line 32
    .line 33
    new-array v3, v2, [I

    .line 34
    .line 35
    iput-object v3, v1, Lk6;->c:[I

    .line 36
    .line 37
    new-array v3, v2, [I

    .line 38
    .line 39
    const/4 v4, 0x0

    .line 40
    move v5, v4

    .line 41
    :goto_0
    if-ge v5, v2, :cond_0

    .line 42
    .line 43
    add-int/lit8 v6, v5, 0x1

    .line 44
    .line 45
    aput v6, v3, v5

    .line 46
    .line 47
    move v5, v6

    .line 48
    goto :goto_0

    .line 49
    :cond_0
    iput-object v3, v1, Lk6;->d:[I

    .line 50
    .line 51
    sput-object v1, Lo6;->e:Lk6;

    .line 52
    .line 53
    new-instance v1, Lr6;

    .line 54
    .line 55
    invoke-direct {v1}, Ljava/lang/Object;-><init>()V

    .line 56
    .line 57
    .line 58
    new-array v3, v2, [I

    .line 59
    .line 60
    iput-object v3, v1, Lr6;->b:[I

    .line 61
    .line 62
    new-array v2, v2, [Ll7;

    .line 63
    .line 64
    iput-object v2, v1, Lr6;->c:[Ll7;

    .line 65
    .line 66
    sput-object v1, Lo6;->f:Lr6;

    .line 67
    .line 68
    sget-object v1, Lo1;->a:Lo1;

    .line 69
    .line 70
    sput-object v1, Lo6;->g:Lo1;

    .line 71
    .line 72
    new-instance v1, La2;

    .line 73
    .line 74
    sget v2, Lo6;->d:I

    .line 75
    .line 76
    add-int/lit8 v3, v2, 0x1

    .line 77
    .line 78
    sput v3, Lo6;->d:I

    .line 79
    .line 80
    invoke-direct {v1, v2, v0}, La2;-><init>(ILm6;)V

    .line 81
    .line 82
    .line 83
    sget-object v0, Lo6;->c:Lm6;

    .line 84
    .line 85
    iget v2, v1, Ly3;->b:I

    .line 86
    .line 87
    invoke-virtual {v0, v2}, Lm6;->e(I)Lm6;

    .line 88
    .line 89
    .line 90
    move-result-object v0

    .line 91
    sput-object v0, Lo6;->c:Lm6;

    .line 92
    .line 93
    new-instance v0, Ljava/util/concurrent/atomic/AtomicReference;

    .line 94
    .line 95
    invoke-direct {v0, v1}, Ljava/util/concurrent/atomic/AtomicReference;-><init>(Ljava/lang/Object;)V

    .line 96
    .line 97
    .line 98
    sput-object v0, Lo6;->h:Ljava/util/concurrent/atomic/AtomicReference;

    .line 99
    .line 100
    invoke-virtual {v0}, Ljava/util/concurrent/atomic/AtomicReference;->get()Ljava/lang/Object;

    .line 101
    .line 102
    .line 103
    move-result-object v0

    .line 104
    check-cast v0, Ly3;

    .line 105
    .line 106
    sput-object v0, Lo6;->i:Ly3;

    .line 107
    .line 108
    new-instance v0, Lk;

    .line 109
    .line 110
    invoke-direct {v0, v4}, Ljava/util/concurrent/atomic/AtomicInteger;-><init>(I)V

    .line 111
    .line 112
    .line 113
    return-void
.end method

.method public static final a(Ls1;)Ljava/lang/Object;
    .registers 4

    .line 1
    sget-object v0, Lo6;->i:Ly3;

    .line 2
    .line 3
    invoke-virtual {v0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 4
    .line 5
    .line 6
    check-cast v0, La2;

    .line 7
    .line 8
    sget-object v0, Lo6;->b:Ljava/lang/Object;

    .line 9
    .line 10
    monitor-enter v0

    .line 11
    :try_start_0
    sget-object v1, Lo6;->h:Ljava/util/concurrent/atomic/AtomicReference;

    .line 12
    .line 13
    invoke-virtual {v1}, Ljava/util/concurrent/atomic/AtomicReference;->get()Ljava/lang/Object;

    .line 14
    .line 15
    .line 16
    move-result-object v1

    .line 17
    move-object v2, v1

    .line 18
    check-cast v2, La2;

    .line 19
    .line 20
    invoke-virtual {v2}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 21
    .line 22
    .line 23
    check-cast v1, Ly3;

    .line 24
    .line 25
    invoke-static {v1, p0}, Lo6;->h(Ly3;Ls1;)Ljava/lang/Object;

    .line 26
    .line 27
    .line 28
    move-result-object p0
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_1

    .line 29
    monitor-exit v0

    .line 30
    monitor-enter v0

    .line 31
    :try_start_1
    invoke-static {}, Lo6;->b()V
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_0

    .line 32
    .line 33
    .line 34
    monitor-exit v0

    .line 35
    return-object p0

    .line 36
    :catchall_0
    move-exception p0

    .line 37
    monitor-exit v0

    .line 38
    throw p0

    .line 39
    :catchall_1
    move-exception p0

    .line 40
    monitor-exit v0

    .line 41
    throw p0
.end method

.method public static final b()V
    .registers 7

    .line 1
    sget-object v0, Lo6;->f:Lr6;

    .line 2
    .line 3
    iget v1, v0, Lr6;->a:I

    .line 4
    .line 5
    const/4 v2, 0x0

    .line 6
    move v3, v2

    .line 7
    move v4, v3

    .line 8
    :goto_0
    const/4 v5, 0x0

    .line 9
    if-ge v3, v1, :cond_3

    .line 10
    .line 11
    iget-object v6, v0, Lr6;->c:[Ll7;

    .line 12
    .line 13
    aget-object v6, v6, v3

    .line 14
    .line 15
    if-eqz v6, :cond_0

    .line 16
    .line 17
    invoke-virtual {v6}, Ljava/lang/ref/Reference;->get()Ljava/lang/Object;

    .line 18
    .line 19
    .line 20
    move-result-object v5

    .line 21
    :cond_0
    if-eqz v5, :cond_2

    .line 22
    .line 23
    check-cast v5, Lc5;

    .line 24
    .line 25
    invoke-static {v5}, Lo6;->d(Lc5;)Z

    .line 26
    .line 27
    .line 28
    move-result v5

    .line 29
    if-eqz v5, :cond_2

    .line 30
    .line 31
    if-eq v4, v3, :cond_1

    .line 32
    .line 33
    iget-object v5, v0, Lr6;->c:[Ll7;

    .line 34
    .line 35
    aput-object v6, v5, v4

    .line 36
    .line 37
    iget-object v5, v0, Lr6;->b:[I

    .line 38
    .line 39
    aget v6, v5, v3

    .line 40
    .line 41
    aput v6, v5, v4

    .line 42
    .line 43
    :cond_1
    add-int/lit8 v4, v4, 0x1

    .line 44
    .line 45
    :cond_2
    add-int/lit8 v3, v3, 0x1

    .line 46
    .line 47
    goto :goto_0

    .line 48
    :cond_3
    move v3, v4

    .line 49
    :goto_1
    if-ge v3, v1, :cond_4

    .line 50
    .line 51
    iget-object v6, v0, Lr6;->c:[Ll7;

    .line 52
    .line 53
    aput-object v5, v6, v3

    .line 54
    .line 55
    iget-object v6, v0, Lr6;->b:[I

    .line 56
    .line 57
    aput v2, v6, v3

    .line 58
    .line 59
    add-int/lit8 v3, v3, 0x1

    .line 60
    .line 61
    goto :goto_1

    .line 62
    :cond_4
    if-eq v4, v1, :cond_5

    .line 63
    .line 64
    iput v4, v0, Lr6;->a:I

    .line 65
    .line 66
    :cond_5
    return-void
.end method

.method public static final c()Ly3;
    .registers 1

    .line 1
    sget-object v0, Lo6;->a:Lk3;

    .line 2
    .line 3
    invoke-virtual {v0}, Lk3;->a()Ljava/lang/Object;

    .line 4
    .line 5
    .line 6
    move-result-object v0

    .line 7
    check-cast v0, Ly3;

    .line 8
    .line 9
    if-nez v0, :cond_0

    .line 10
    .line 11
    sget-object v0, Lo6;->h:Ljava/util/concurrent/atomic/AtomicReference;

    .line 12
    .line 13
    invoke-virtual {v0}, Ljava/util/concurrent/atomic/AtomicReference;->get()Ljava/lang/Object;

    .line 14
    .line 15
    .line 16
    move-result-object v0

    .line 17
    check-cast v0, Ly3;

    .line 18
    .line 19
    :cond_0
    return-object v0
.end method

.method public static final d(Lc5;)Z
    .registers 11

    .line 1
    iget-object v0, p0, Lc5;->c:Lp6;

    .line 2
    .line 3
    sget v1, Lo6;->d:I

    .line 4
    .line 5
    sget-object v2, Lo6;->e:Lk6;

    .line 6
    .line 7
    iget v3, v2, Lk6;->a:I

    .line 8
    .line 9
    const/4 v4, 0x0

    .line 10
    if-lez v3, :cond_0

    .line 11
    .line 12
    iget-object v1, v2, Lk6;->b:[I

    .line 13
    .line 14
    aget v1, v1, v4

    .line 15
    .line 16
    :cond_0
    const/4 v2, 0x0

    .line 17
    move-object v3, v2

    .line 18
    move v5, v4

    .line 19
    :goto_0
    if-eqz v0, :cond_8

    .line 20
    .line 21
    iget v6, v0, Lp6;->a:I

    .line 22
    .line 23
    if-eqz v6, :cond_7

    .line 24
    .line 25
    if-ge v6, v1, :cond_6

    .line 26
    .line 27
    if-nez v2, :cond_1

    .line 28
    .line 29
    add-int/lit8 v5, v5, 0x1

    .line 30
    .line 31
    move-object v2, v0

    .line 32
    goto :goto_3

    .line 33
    :cond_1
    iget v7, v2, Lp6;->a:I

    .line 34
    .line 35
    if-ge v6, v7, :cond_2

    .line 36
    .line 37
    move-object v6, v2

    .line 38
    move-object v2, v0

    .line 39
    goto :goto_1

    .line 40
    :cond_2
    move-object v6, v0

    .line 41
    :goto_1
    if-nez v3, :cond_5

    .line 42
    .line 43
    iget-object v3, p0, Lc5;->c:Lp6;

    .line 44
    .line 45
    move-object v7, v3

    .line 46
    :goto_2
    if-eqz v3, :cond_4

    .line 47
    .line 48
    iget v8, v3, Lp6;->a:I

    .line 49
    .line 50
    if-ge v8, v1, :cond_5

    .line 51
    .line 52
    iget v9, v7, Lp6;->a:I

    .line 53
    .line 54
    if-ge v9, v8, :cond_3

    .line 55
    .line 56
    move-object v7, v3

    .line 57
    :cond_3
    iget-object v3, v3, Lp6;->b:Lp6;

    .line 58
    .line 59
    goto :goto_2

    .line 60
    :cond_4
    move-object v3, v7

    .line 61
    :cond_5
    iput v4, v2, Lp6;->a:I

    .line 62
    .line 63
    iget-object v7, v3, Lp6;->c:Ljava/lang/Object;

    .line 64
    .line 65
    iput-object v7, v2, Lp6;->c:Ljava/lang/Object;

    .line 66
    .line 67
    move-object v2, v6

    .line 68
    goto :goto_3

    .line 69
    :cond_6
    add-int/lit8 v5, v5, 0x1

    .line 70
    .line 71
    :cond_7
    :goto_3
    iget-object v0, v0, Lp6;->b:Lp6;

    .line 72
    .line 73
    goto :goto_0

    .line 74
    :cond_8
    const/4 p0, 0x1

    .line 75
    if-le v5, p0, :cond_9

    .line 76
    .line 77
    return p0

    .line 78
    :cond_9
    return v4
.end method

.method public static final e(Lc5;)V
    .registers 10

    .line 1
    invoke-static {p0}, Lo6;->d(Lc5;)Z

    .line 2
    .line 3
    .line 4
    move-result v0

    .line 5
    if-eqz v0, :cond_e

    .line 6
    .line 7
    sget-object v0, Lo6;->f:Lr6;

    .line 8
    .line 9
    iget v1, v0, Lr6;->a:I

    .line 10
    .line 11
    invoke-static {p0}, Ljava/lang/System;->identityHashCode(Ljava/lang/Object;)I

    .line 12
    .line 13
    .line 14
    move-result v2

    .line 15
    const/4 v3, 0x0

    .line 16
    const/4 v4, -0x1

    .line 17
    if-lez v1, :cond_c

    .line 18
    .line 19
    iget v5, v0, Lr6;->a:I

    .line 20
    .line 21
    add-int/lit8 v5, v5, -0x1

    .line 22
    .line 23
    move v6, v3

    .line 24
    :goto_0
    if-gt v6, v5, :cond_b

    .line 25
    .line 26
    add-int v7, v6, v5

    .line 27
    .line 28
    ushr-int/lit8 v7, v7, 0x1

    .line 29
    .line 30
    iget-object v8, v0, Lr6;->b:[I

    .line 31
    .line 32
    aget v8, v8, v7

    .line 33
    .line 34
    if-ge v8, v2, :cond_0

    .line 35
    .line 36
    add-int/lit8 v6, v7, 0x1

    .line 37
    .line 38
    goto :goto_0

    .line 39
    :cond_0
    if-le v8, v2, :cond_1

    .line 40
    .line 41
    add-int/lit8 v5, v7, -0x1

    .line 42
    .line 43
    goto :goto_0

    .line 44
    :cond_1
    iget-object v5, v0, Lr6;->c:[Ll7;

    .line 45
    .line 46
    aget-object v5, v5, v7

    .line 47
    .line 48
    const/4 v6, 0x0

    .line 49
    if-eqz v5, :cond_2

    .line 50
    .line 51
    invoke-virtual {v5}, Ljava/lang/ref/Reference;->get()Ljava/lang/Object;

    .line 52
    .line 53
    .line 54
    move-result-object v5

    .line 55
    goto :goto_1

    .line 56
    :cond_2
    move-object v5, v6

    .line 57
    :goto_1
    if-eq p0, v5, :cond_8

    .line 58
    .line 59
    add-int/lit8 v5, v7, -0x1

    .line 60
    .line 61
    :goto_2
    if-ge v4, v5, :cond_5

    .line 62
    .line 63
    iget-object v8, v0, Lr6;->b:[I

    .line 64
    .line 65
    aget v8, v8, v5

    .line 66
    .line 67
    if-ne v8, v2, :cond_5

    .line 68
    .line 69
    iget-object v8, v0, Lr6;->c:[Ll7;

    .line 70
    .line 71
    aget-object v8, v8, v5

    .line 72
    .line 73
    if-eqz v8, :cond_3

    .line 74
    .line 75
    invoke-virtual {v8}, Ljava/lang/ref/Reference;->get()Ljava/lang/Object;

    .line 76
    .line 77
    .line 78
    move-result-object v8

    .line 79
    goto :goto_3

    .line 80
    :cond_3
    move-object v8, v6

    .line 81
    :goto_3
    if-ne v8, p0, :cond_4

    .line 82
    .line 83
    move v4, v5

    .line 84
    goto :goto_6

    .line 85
    :cond_4
    add-int/lit8 v5, v5, -0x1

    .line 86
    .line 87
    goto :goto_2

    .line 88
    :cond_5
    add-int/lit8 v7, v7, 0x1

    .line 89
    .line 90
    iget v4, v0, Lr6;->a:I

    .line 91
    .line 92
    :goto_4
    if-ge v7, v4, :cond_a

    .line 93
    .line 94
    iget-object v5, v0, Lr6;->b:[I

    .line 95
    .line 96
    aget v5, v5, v7

    .line 97
    .line 98
    if-eq v5, v2, :cond_6

    .line 99
    .line 100
    add-int/lit8 v7, v7, 0x1

    .line 101
    .line 102
    neg-int v4, v7

    .line 103
    goto :goto_6

    .line 104
    :cond_6
    iget-object v5, v0, Lr6;->c:[Ll7;

    .line 105
    .line 106
    aget-object v5, v5, v7

    .line 107
    .line 108
    if-eqz v5, :cond_7

    .line 109
    .line 110
    invoke-virtual {v5}, Ljava/lang/ref/Reference;->get()Ljava/lang/Object;

    .line 111
    .line 112
    .line 113
    move-result-object v5

    .line 114
    goto :goto_5

    .line 115
    :cond_7
    move-object v5, v6

    .line 116
    :goto_5
    if-ne v5, p0, :cond_9

    .line 117
    .line 118
    :cond_8
    move v4, v7

    .line 119
    goto :goto_6

    .line 120
    :cond_9
    add-int/lit8 v7, v7, 0x1

    .line 121
    .line 122
    goto :goto_4

    .line 123
    :cond_a
    iget v4, v0, Lr6;->a:I

    .line 124
    .line 125
    add-int/lit8 v4, v4, 0x1

    .line 126
    .line 127
    neg-int v4, v4

    .line 128
    goto :goto_6

    .line 129
    :cond_b
    add-int/lit8 v6, v6, 0x1

    .line 130
    .line 131
    neg-int v4, v6

    .line 132
    :goto_6
    if-gez v4, :cond_e

    .line 133
    .line 134
    :cond_c
    add-int/lit8 v4, v4, 0x1

    .line 135
    .line 136
    neg-int v4, v4

    .line 137
    iget-object v5, v0, Lr6;->c:[Ll7;

    .line 138
    .line 139
    array-length v6, v5

    .line 140
    if-ne v1, v6, :cond_d

    .line 141
    .line 142
    shl-int/lit8 v6, v6, 0x1

    .line 143
    .line 144
    new-array v7, v6, [Ll7;

    .line 145
    .line 146
    new-array v6, v6, [I

    .line 147
    .line 148
    add-int/lit8 v8, v4, 0x1

    .line 149
    .line 150
    invoke-static {v5, v7, v8, v4, v1}, Li;->o([Ljava/lang/Object;[Ljava/lang/Object;III)V

    .line 151
    .line 152
    .line 153
    iget-object v5, v0, Lr6;->c:[Ll7;

    .line 154
    .line 155
    invoke-static {v5, v7, v3, v3, v4}, Li;->o([Ljava/lang/Object;[Ljava/lang/Object;III)V

    .line 156
    .line 157
    .line 158
    iget-object v3, v0, Lr6;->b:[I

    .line 159
    .line 160
    invoke-static {v3, v6, v8, v4, v1}, Li;->n([I[IIII)V

    .line 161
    .line 162
    .line 163
    iget-object v1, v0, Lr6;->b:[I

    .line 164
    .line 165
    const/4 v3, 0x6

    .line 166
    invoke-static {v1, v6, v4, v3}, Li;->p([I[III)V

    .line 167
    .line 168
    .line 169
    iput-object v7, v0, Lr6;->c:[Ll7;

    .line 170
    .line 171
    iput-object v6, v0, Lr6;->b:[I

    .line 172
    .line 173
    goto :goto_7

    .line 174
    :cond_d
    add-int/lit8 v3, v4, 0x1

    .line 175
    .line 176
    invoke-static {v5, v5, v3, v4, v1}, Li;->o([Ljava/lang/Object;[Ljava/lang/Object;III)V

    .line 177
    .line 178
    .line 179
    iget-object v5, v0, Lr6;->b:[I

    .line 180
    .line 181
    invoke-static {v5, v5, v3, v4, v1}, Li;->n([I[IIII)V

    .line 182
    .line 183
    .line 184
    :goto_7
    iget-object v1, v0, Lr6;->c:[Ll7;

    .line 185
    .line 186
    new-instance v3, Ll7;

    .line 187
    .line 188
    invoke-direct {v3, p0}, Ljava/lang/ref/WeakReference;-><init>(Ljava/lang/Object;)V

    .line 189
    .line 190
    .line 191
    aput-object v3, v1, v4

    .line 192
    .line 193
    iget-object p0, v0, Lr6;->b:[I

    .line 194
    .line 195
    aput v2, p0, v4

    .line 196
    .line 197
    iget p0, v0, Lr6;->a:I

    .line 198
    .line 199
    add-int/lit8 p0, p0, 0x1

    .line 200
    .line 201
    iput p0, v0, Lr6;->a:I

    .line 202
    .line 203
    :cond_e
    return-void
.end method

.method public static final f(Lp6;ILm6;)Lp6;
    .registers 7

    .line 1
    const/4 v0, 0x0

    .line 2
    move-object v1, v0

    .line 3
    :goto_0
    if-eqz p0, :cond_2

    .line 4
    .line 5
    iget v2, p0, Lp6;->a:I

    .line 6
    .line 7
    if-eqz v2, :cond_1

    .line 8
    .line 9
    if-gt v2, p1, :cond_1

    .line 10
    .line 11
    invoke-virtual {p2, v2}, Lm6;->c(I)Z

    .line 12
    .line 13
    .line 14
    move-result v2

    .line 15
    if-nez v2, :cond_1

    .line 16
    .line 17
    if-eqz v1, :cond_0

    .line 18
    .line 19
    iget v2, v1, Lp6;->a:I

    .line 20
    .line 21
    iget v3, p0, Lp6;->a:I

    .line 22
    .line 23
    if-ge v2, v3, :cond_1

    .line 24
    .line 25
    :cond_0
    move-object v1, p0

    .line 26
    :cond_1
    iget-object p0, p0, Lp6;->b:Lp6;

    .line 27
    .line 28
    goto :goto_0

    .line 29
    :cond_2
    if-eqz v1, :cond_3

    .line 30
    .line 31
    return-object v1

    .line 32
    :cond_3
    return-object v0
.end method

.method public static final g(I)V
    .registers 9

    .line 1
    sget-object v0, Lo6;->e:Lk6;

    .line 2
    .line 3
    iget-object v1, v0, Lk6;->d:[I

    .line 4
    .line 5
    aget v1, v1, p0

    .line 6
    .line 7
    iget v2, v0, Lk6;->a:I

    .line 8
    .line 9
    add-int/lit8 v2, v2, -0x1

    .line 10
    .line 11
    invoke-virtual {v0, v1, v2}, Lk6;->b(II)V

    .line 12
    .line 13
    .line 14
    iget v2, v0, Lk6;->a:I

    .line 15
    .line 16
    add-int/lit8 v2, v2, -0x1

    .line 17
    .line 18
    iput v2, v0, Lk6;->a:I

    .line 19
    .line 20
    iget-object v2, v0, Lk6;->b:[I

    .line 21
    .line 22
    aget v3, v2, v1

    .line 23
    .line 24
    move v4, v1

    .line 25
    :goto_0
    if-lez v4, :cond_0

    .line 26
    .line 27
    add-int/lit8 v5, v4, 0x1

    .line 28
    .line 29
    shr-int/lit8 v5, v5, 0x1

    .line 30
    .line 31
    add-int/lit8 v5, v5, -0x1

    .line 32
    .line 33
    aget v6, v2, v5

    .line 34
    .line 35
    if-le v6, v3, :cond_0

    .line 36
    .line 37
    invoke-virtual {v0, v5, v4}, Lk6;->b(II)V

    .line 38
    .line 39
    .line 40
    move v4, v5

    .line 41
    goto :goto_0

    .line 42
    :cond_0
    iget-object v2, v0, Lk6;->b:[I

    .line 43
    .line 44
    iget v3, v0, Lk6;->a:I

    .line 45
    .line 46
    shr-int/lit8 v3, v3, 0x1

    .line 47
    .line 48
    :goto_1
    if-ge v1, v3, :cond_2

    .line 49
    .line 50
    add-int/lit8 v4, v1, 0x1

    .line 51
    .line 52
    shl-int/lit8 v4, v4, 0x1

    .line 53
    .line 54
    add-int/lit8 v5, v4, -0x1

    .line 55
    .line 56
    iget v6, v0, Lk6;->a:I

    .line 57
    .line 58
    if-ge v4, v6, :cond_1

    .line 59
    .line 60
    aget v6, v2, v4

    .line 61
    .line 62
    aget v7, v2, v5

    .line 63
    .line 64
    if-ge v6, v7, :cond_1

    .line 65
    .line 66
    aget v5, v2, v1

    .line 67
    .line 68
    if-ge v6, v5, :cond_2

    .line 69
    .line 70
    invoke-virtual {v0, v4, v1}, Lk6;->b(II)V

    .line 71
    .line 72
    .line 73
    move v1, v4

    .line 74
    goto :goto_1

    .line 75
    :cond_1
    aget v4, v2, v5

    .line 76
    .line 77
    aget v6, v2, v1

    .line 78
    .line 79
    if-ge v4, v6, :cond_2

    .line 80
    .line 81
    invoke-virtual {v0, v5, v1}, Lk6;->b(II)V

    .line 82
    .line 83
    .line 84
    move v1, v5

    .line 85
    goto :goto_1

    .line 86
    :cond_2
    iget-object v1, v0, Lk6;->d:[I

    .line 87
    .line 88
    iget v2, v0, Lk6;->e:I

    .line 89
    .line 90
    aput v2, v1, p0

    .line 91
    .line 92
    iput p0, v0, Lk6;->e:I

    .line 93
    .line 94
    return-void
.end method

.method public static final h(Ly3;Ls1;)Ljava/lang/Object;
    .registers 7

    .line 1
    sget-object v0, Lo6;->c:Lm6;

    .line 2
    .line 3
    iget v1, p0, Ly3;->b:I

    .line 4
    .line 5
    invoke-virtual {v0, v1}, Lm6;->b(I)Lm6;

    .line 6
    .line 7
    .line 8
    move-result-object v0

    .line 9
    invoke-interface {p1, v0}, Ls1;->g(Ljava/lang/Object;)Ljava/lang/Object;

    .line 10
    .line 11
    .line 12
    move-result-object p1

    .line 13
    sget-object v0, Lo6;->b:Ljava/lang/Object;

    .line 14
    .line 15
    monitor-enter v0

    .line 16
    :try_start_0
    sget v1, Lo6;->d:I

    .line 17
    .line 18
    add-int/lit8 v2, v1, 0x1

    .line 19
    .line 20
    sput v2, Lo6;->d:I

    .line 21
    .line 22
    sget-object v2, Lo6;->c:Lm6;

    .line 23
    .line 24
    iget v3, p0, Ly3;->b:I

    .line 25
    .line 26
    invoke-virtual {v2, v3}, Lm6;->b(I)Lm6;

    .line 27
    .line 28
    .line 29
    move-result-object v2

    .line 30
    sput-object v2, Lo6;->c:Lm6;

    .line 31
    .line 32
    sget-object v3, Lo6;->h:Ljava/util/concurrent/atomic/AtomicReference;

    .line 33
    .line 34
    new-instance v4, La2;

    .line 35
    .line 36
    invoke-direct {v4, v1, v2}, La2;-><init>(ILm6;)V

    .line 37
    .line 38
    .line 39
    invoke-virtual {v3, v4}, Ljava/util/concurrent/atomic/AtomicReference;->set(Ljava/lang/Object;)V

    .line 40
    .line 41
    .line 42
    invoke-virtual {p0}, Ly3;->c()V

    .line 43
    .line 44
    .line 45
    sget-object p0, Lo6;->c:Lm6;

    .line 46
    .line 47
    invoke-virtual {p0, v1}, Lm6;->e(I)Lm6;

    .line 48
    .line 49
    .line 50
    move-result-object p0

    .line 51
    sput-object p0, Lo6;->c:Lm6;
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 52
    .line 53
    monitor-exit v0

    .line 54
    return-object p1

    .line 55
    :catchall_0
    move-exception p0

    .line 56
    monitor-exit v0

    .line 57
    throw p0
.end method

.method public static final i(Ly3;)V
    .registers 4

    .line 1
    sget-object v0, Lo6;->c:Lm6;

    .line 2
    .line 3
    iget v1, p0, Ly3;->b:I

    .line 4
    .line 5
    invoke-virtual {v0, v1}, Lm6;->c(I)Z

    .line 6
    .line 7
    .line 8
    move-result v0

    .line 9
    if-nez v0, :cond_1

    .line 10
    .line 11
    new-instance v0, Ljava/lang/StringBuilder;

    .line 12
    .line 13
    const-string v1, "Snapshot is not open: id="

    .line 14
    .line 15
    invoke-direct {v0, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 16
    .line 17
    .line 18
    iget v1, p0, Ly3;->b:I

    .line 19
    .line 20
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 21
    .line 22
    .line 23
    const-string v1, ", disposed="

    .line 24
    .line 25
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 26
    .line 27
    .line 28
    iget-boolean v1, p0, Ly3;->c:Z

    .line 29
    .line 30
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;

    .line 31
    .line 32
    .line 33
    const-string v1, ", applied="

    .line 34
    .line 35
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 36
    .line 37
    .line 38
    iget-boolean p0, p0, Ly3;->k:Z

    .line 39
    .line 40
    invoke-static {p0}, Ljava/lang/Boolean;->valueOf(Z)Ljava/lang/Boolean;

    .line 41
    .line 42
    .line 43
    move-result-object p0

    .line 44
    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 45
    .line 46
    .line 47
    const-string p0, ", lowestPin="

    .line 48
    .line 49
    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 50
    .line 51
    .line 52
    sget-object p0, Lo6;->b:Ljava/lang/Object;

    .line 53
    .line 54
    monitor-enter p0

    .line 55
    :try_start_0
    sget-object v1, Lo6;->e:Lk6;

    .line 56
    .line 57
    iget v2, v1, Lk6;->a:I

    .line 58
    .line 59
    if-lez v2, :cond_0

    .line 60
    .line 61
    iget-object v1, v1, Lk6;->b:[I

    .line 62
    .line 63
    const/4 v2, 0x0

    .line 64
    aget v1, v1, v2
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 65
    .line 66
    goto :goto_0

    .line 67
    :cond_0
    const/4 v1, -0x1

    .line 68
    :goto_0
    monitor-exit p0

    .line 69
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 70
    .line 71
    .line 72
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 73
    .line 74
    .line 75
    move-result-object p0

    .line 76
    new-instance v0, Ljava/lang/IllegalStateException;

    .line 77
    .line 78
    invoke-virtual {p0}, Ljava/lang/Object;->toString()Ljava/lang/String;

    .line 79
    .line 80
    .line 81
    move-result-object p0

    .line 82
    invoke-direct {v0, p0}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    .line 83
    .line 84
    .line 85
    throw v0

    .line 86
    :catchall_0
    move-exception v0

    .line 87
    monitor-exit p0

    .line 88
    throw v0

    .line 89
    :cond_1
    return-void
.end method
