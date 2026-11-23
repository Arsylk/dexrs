.class public final La4;
.super Ly3;
.source "r8-map-id-51b7c2a698360ed2c7c4ff0c103159230dddd74318da3a5b414e75911d2d71d2"


# instance fields
.field public final m:Ly3;

.field public n:Z


# direct methods
.method public constructor <init>(ILm6;Ls1;Ls1;Ly3;)V
    .registers 6

    .line 1
    invoke-direct {p0, p1, p2, p3, p4}, Ly3;-><init>(ILm6;Ls1;Ls1;)V

    .line 2
    .line 3
    .line 4
    iput-object p5, p0, La4;->m:Ly3;

    .line 5
    .line 6
    invoke-virtual {p5}, Ly3;->d()V

    .line 7
    .line 8
    .line 9
    return-void
.end method


# virtual methods
.method public final b()Lk7;
    .registers 9

    .line 1
    iget-object v0, p0, La4;->m:Ly3;

    .line 2
    .line 3
    iget-boolean v1, v0, Ly3;->k:Z

    .line 4
    .line 5
    if-nez v1, :cond_7

    .line 6
    .line 7
    iget-boolean v0, v0, Ly3;->c:Z

    .line 8
    .line 9
    if-nez v0, :cond_7

    .line 10
    .line 11
    iget v0, p0, Ly3;->b:I

    .line 12
    .line 13
    sget-object v1, Lo6;->b:Ljava/lang/Object;

    .line 14
    .line 15
    monitor-enter v1

    .line 16
    :try_start_0
    invoke-static {p0}, Lo6;->i(Ly3;)V

    .line 17
    .line 18
    .line 19
    monitor-enter v1
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_2

    .line 20
    :try_start_1
    sget-object v2, Lo6;->c:Lm6;

    .line 21
    .line 22
    iget v3, p0, Ly3;->b:I

    .line 23
    .line 24
    invoke-virtual {v2, v3}, Lm6;->b(I)Lm6;

    .line 25
    .line 26
    .line 27
    move-result-object v2

    .line 28
    iget-object v3, p0, Ly3;->h:Lm6;

    .line 29
    .line 30
    invoke-virtual {v2, v3}, Lm6;->a(Lm6;)Lm6;

    .line 31
    .line 32
    .line 33
    move-result-object v2

    .line 34
    sput-object v2, Lo6;->c:Lm6;

    .line 35
    .line 36
    iget-object v2, p0, Ly3;->i:[I

    .line 37
    .line 38
    array-length v2, v2

    .line 39
    const/4 v3, 0x0

    .line 40
    move v4, v3

    .line 41
    :goto_0
    if-ge v4, v2, :cond_0

    .line 42
    .line 43
    iget-object v5, p0, Ly3;->i:[I

    .line 44
    .line 45
    aget v5, v5, v4

    .line 46
    .line 47
    invoke-static {v5}, Lo6;->g(I)V

    .line 48
    .line 49
    .line 50
    add-int/lit8 v4, v4, 0x1

    .line 51
    .line 52
    goto :goto_0

    .line 53
    :cond_0
    iget v2, p0, Ly3;->d:I

    .line 54
    .line 55
    const/4 v4, -0x1

    .line 56
    if-ltz v2, :cond_1

    .line 57
    .line 58
    invoke-static {v2}, Lo6;->g(I)V

    .line 59
    .line 60
    .line 61
    iput v4, p0, Ly3;->d:I
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_1

    .line 62
    .line 63
    :cond_1
    :try_start_2
    monitor-exit v1

    .line 64
    iget-object v2, p0, La4;->m:Ly3;

    .line 65
    .line 66
    iget v5, v2, Ly3;->b:I

    .line 67
    .line 68
    if-ge v5, v0, :cond_2

    .line 69
    .line 70
    invoke-virtual {v2}, Ly3;->a()V

    .line 71
    .line 72
    .line 73
    :cond_2
    iget-object v2, p0, La4;->m:Ly3;

    .line 74
    .line 75
    iget-object v5, v2, Ly3;->a:Lm6;

    .line 76
    .line 77
    invoke-virtual {v5, v0}, Lm6;->b(I)Lm6;

    .line 78
    .line 79
    .line 80
    move-result-object v5

    .line 81
    iget-object v6, p0, Ly3;->h:Lm6;

    .line 82
    .line 83
    invoke-virtual {v5, v6}, Lm6;->a(Lm6;)Lm6;

    .line 84
    .line 85
    .line 86
    move-result-object v5

    .line 87
    iput-object v5, v2, Ly3;->a:Lm6;

    .line 88
    .line 89
    iget-object v2, p0, La4;->m:Ly3;

    .line 90
    .line 91
    invoke-virtual {v2, v0}, Ly3;->g(I)V

    .line 92
    .line 93
    .line 94
    iget-object v0, p0, La4;->m:Ly3;

    .line 95
    .line 96
    iget v2, p0, Ly3;->d:I

    .line 97
    .line 98
    iput v4, p0, Ly3;->d:I

    .line 99
    .line 100
    if-ltz v2, :cond_3

    .line 101
    .line 102
    iget-object v4, v0, Ly3;->i:[I

    .line 103
    .line 104
    invoke-virtual {v4}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 105
    .line 106
    .line 107
    array-length v5, v4

    .line 108
    add-int/lit8 v6, v5, 0x1

    .line 109
    .line 110
    invoke-static {v4, v6}, Ljava/util/Arrays;->copyOf([II)[I

    .line 111
    .line 112
    .line 113
    move-result-object v4

    .line 114
    aput v2, v4, v5

    .line 115
    .line 116
    iput-object v4, v0, Ly3;->i:[I

    .line 117
    .line 118
    goto :goto_1

    .line 119
    :cond_3
    invoke-virtual {v0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 120
    .line 121
    .line 122
    :goto_1
    iget-object v0, p0, La4;->m:Ly3;

    .line 123
    .line 124
    iget-object v2, p0, Ly3;->h:Lm6;

    .line 125
    .line 126
    invoke-virtual {v0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 127
    .line 128
    .line 129
    sget-object v4, Lo6;->b:Ljava/lang/Object;

    .line 130
    .line 131
    monitor-enter v4
    :try_end_2
    .catchall {:try_start_2 .. :try_end_2} :catchall_2

    .line 132
    :try_start_3
    iget-object v5, v0, Ly3;->h:Lm6;

    .line 133
    .line 134
    invoke-virtual {v5, v2}, Lm6;->d(Lm6;)Lm6;

    .line 135
    .line 136
    .line 137
    move-result-object v2

    .line 138
    iput-object v2, v0, Ly3;->h:Lm6;
    :try_end_3
    .catchall {:try_start_3 .. :try_end_3} :catchall_0

    .line 139
    .line 140
    :try_start_4
    monitor-exit v4

    .line 141
    iget-object v0, p0, La4;->m:Ly3;

    .line 142
    .line 143
    iget-object v2, p0, Ly3;->i:[I

    .line 144
    .line 145
    invoke-virtual {v0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 146
    .line 147
    .line 148
    array-length v4, v2

    .line 149
    if-eqz v4, :cond_5

    .line 150
    .line 151
    iget-object v4, v0, Ly3;->i:[I

    .line 152
    .line 153
    array-length v5, v4

    .line 154
    if-eqz v5, :cond_4

    .line 155
    .line 156
    array-length v5, v4

    .line 157
    array-length v6, v2

    .line 158
    add-int v7, v5, v6

    .line 159
    .line 160
    invoke-static {v4, v7}, Ljava/util/Arrays;->copyOf([II)[I

    .line 161
    .line 162
    .line 163
    move-result-object v4

    .line 164
    invoke-static {v2, v3, v4, v5, v6}, Ljava/lang/System;->arraycopy(Ljava/lang/Object;ILjava/lang/Object;II)V

    .line 165
    .line 166
    .line 167
    move-object v2, v4

    .line 168
    :cond_4
    iput-object v2, v0, Ly3;->i:[I
    :try_end_4
    .catchall {:try_start_4 .. :try_end_4} :catchall_2

    .line 169
    .line 170
    :cond_5
    monitor-exit v1

    .line 171
    const/4 v0, 0x1

    .line 172
    iput-boolean v0, p0, Ly3;->k:Z

    .line 173
    .line 174
    iget-boolean v1, p0, La4;->n:Z

    .line 175
    .line 176
    if-nez v1, :cond_6

    .line 177
    .line 178
    iput-boolean v0, p0, La4;->n:Z

    .line 179
    .line 180
    iget-object p0, p0, La4;->m:Ly3;

    .line 181
    .line 182
    invoke-virtual {p0}, Ly3;->e()V

    .line 183
    .line 184
    .line 185
    :cond_6
    sget-object p0, Lj6;->c:Lj6;

    .line 186
    .line 187
    return-object p0

    .line 188
    :catchall_0
    move-exception p0

    .line 189
    :try_start_5
    monitor-exit v4

    .line 190
    throw p0

    .line 191
    :catchall_1
    move-exception p0

    .line 192
    monitor-exit v1

    .line 193
    throw p0
    :try_end_5
    .catchall {:try_start_5 .. :try_end_5} :catchall_2

    .line 194
    :catchall_2
    move-exception p0

    .line 195
    monitor-exit v1

    .line 196
    throw p0

    .line 197
    :cond_7
    new-instance p0, Li6;

    .line 198
    .line 199
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 200
    .line 201
    .line 202
    return-object p0
.end method

.method public final c()V
    .registers 2

    .line 1
    iget-boolean v0, p0, Ly3;->c:Z

    .line 2
    .line 3
    if-nez v0, :cond_0

    .line 4
    .line 5
    invoke-super {p0}, Ly3;->c()V

    .line 6
    .line 7
    .line 8
    iget-boolean v0, p0, La4;->n:Z

    .line 9
    .line 10
    if-nez v0, :cond_0

    .line 11
    .line 12
    const/4 v0, 0x1

    .line 13
    iput-boolean v0, p0, La4;->n:Z

    .line 14
    .line 15
    iget-object p0, p0, La4;->m:Ly3;

    .line 16
    .line 17
    invoke-virtual {p0}, Ly3;->e()V

    .line 18
    .line 19
    .line 20
    :cond_0
    return-void
.end method
