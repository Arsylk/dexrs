.class public final Lx0;
.super Ljava/lang/Object;
.source "r8-map-id-cfa12b1cfa6a89a702474cfdabc2d0b684279175217082a2835bd280ff9faaa4"

# interfaces
.implements Lu0;


# instance fields
.field public A:Le;

.field public B:Lp1;

.field public C:Z

.field public D:I

.field public final a:Lb4;

.field public final b:Lf6;

.field public final c:Ln;

.field public final d:Lb1;

.field public final e:Lm5;

.field public f:Le5;

.field public g:I

.field public h:I

.field public i:I

.field public final j:Ll2;

.field public k:[I

.field public l:Lm3;

.field public final m:Ljava/util/ArrayList;

.field public final n:Ll2;

.field public o:Lf5;

.field public p:Z

.field public final q:Ll2;

.field public r:I

.field public s:Z

.field public final t:Ld1;

.field public final u:Lm5;

.field public v:Z

.field public w:Le6;

.field public x:Lf6;

.field public y:Lh6;

.field public final z:Lv0;


# direct methods
.method public constructor <init>(Lb4;Ls5;Lf6;Lw3;Ln;Ln;Lb1;)V
    .registers 8

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 2
    iput-object p1, p0, Lx0;->a:Lb4;

    .line 3
    iput-object p3, p0, Lx0;->b:Lf6;

    .line 4
    iput-object p5, p0, Lx0;->c:Ln;

    .line 5
    iput-object p7, p0, Lx0;->d:Lb1;

    .line 6
    new-instance p1, Lm5;

    const/4 p2, 0x1

    invoke-direct {p1, p2}, Lm5;-><init>(B)V

    iput-object p1, p0, Lx0;->e:Lm5;

    .line 7
    new-instance p1, Ll2;

    invoke-direct {p1}, Ll2;-><init>()V

    iput-object p1, p0, Lx0;->j:Ll2;

    .line 8
    new-instance p1, Ljava/util/ArrayList;

    invoke-direct {p1}, Ljava/util/ArrayList;-><init>()V

    iput-object p1, p0, Lx0;->m:Ljava/util/ArrayList;

    .line 9
    new-instance p1, Ll2;

    invoke-direct {p1}, Ll2;-><init>()V

    iput-object p1, p0, Lx0;->n:Ll2;

    .line 10
    sget-object p1, Lf5;->b:Lf5;

    .line 11
    iput-object p1, p0, Lx0;->o:Lf5;

    .line 12
    new-instance p1, Ll2;

    invoke-direct {p1}, Ll2;-><init>()V

    iput-object p1, p0, Lx0;->q:Ll2;

    .line 13
    sget-object p1, Ls5;->n:Ljava/util/concurrent/atomic/AtomicReference;

    invoke-virtual {p1}, Ljava/util/concurrent/atomic/AtomicReference;->get()Ljava/lang/Object;

    move-result-object p4

    check-cast p4, Ljava/lang/Boolean;

    invoke-virtual {p4}, Ljava/lang/Boolean;->booleanValue()Z

    move-result p4

    .line 14
    iput-boolean p4, p0, Lx0;->s:Z

    .line 15
    new-instance p4, Ld1;

    const/16 p6, 0xb

    .line 16
    invoke-direct {p4, p6}, Ld1;-><init>(B)V

    .line 17
    iput-object p4, p0, Lx0;->t:Ld1;

    .line 18
    new-instance p4, Lm5;

    invoke-direct {p4, p2}, Lm5;-><init>(B)V

    iput-object p4, p0, Lx0;->u:Lm5;

    .line 19
    invoke-virtual {p3}, Lf6;->b()Le6;

    move-result-object p3

    invoke-virtual {p3}, Le6;->c()V

    iput-object p3, p0, Lx0;->w:Le6;

    .line 20
    new-instance p3, Lf6;

    invoke-direct {p3}, Lf6;-><init>()V

    .line 21
    invoke-virtual {p1}, Ljava/util/concurrent/atomic/AtomicReference;->get()Ljava/lang/Object;

    move-result-object p1

    check-cast p1, Ljava/lang/Boolean;

    invoke-virtual {p1}, Ljava/lang/Boolean;->booleanValue()Z

    move-result p1

    if-eqz p1, :cond_0

    .line 22
    new-instance p1, Lo3;

    invoke-direct {p1}, Lo3;-><init>()V

    iput-object p1, p3, Lf6;->j:Lo3;

    .line 23
    :cond_0
    iput-object p3, p0, Lx0;->x:Lf6;

    .line 24
    invoke-virtual {p3}, Lf6;->c()Lh6;

    move-result-object p1

    invoke-virtual {p1, p2}, Lh6;->e(Z)V

    iput-object p1, p0, Lx0;->y:Lh6;

    .line 25
    new-instance p1, Lv0;

    invoke-direct {p1, p0, p5}, Lv0;-><init>(Lx0;Ln;)V

    iput-object p1, p0, Lx0;->z:Lv0;

    .line 26
    iget-object p1, p0, Lx0;->x:Lf6;

    .line 27
    invoke-virtual {p1}, Lf6;->b()Le6;

    move-result-object p1

    const/4 p2, 0x0

    .line 28
    :try_start_0
    invoke-virtual {p1, p2}, Le6;->a(I)Le;

    move-result-object p2
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 29
    invoke-virtual {p1}, Le6;->c()V

    .line 30
    iput-object p2, p0, Lx0;->A:Le;

    .line 31
    new-instance p1, Lp1;

    invoke-direct {p1}, Lp1;-><init>()V

    iput-object p1, p0, Lx0;->B:Lp1;

    return-void

    :catchall_0
    move-exception p0

    .line 32
    invoke-virtual {p1}, Le6;->c()V

    throw p0
.end method

.method public static final v(Lx0;IZI)I
    .registers 15

    .line 1
    iget-object v0, p0, Lx0;->z:Lv0;

    .line 2
    .line 3
    iget-object v1, p0, Lx0;->w:Le6;

    .line 4
    .line 5
    iget-object v2, v1, Le6;->b:[I

    .line 6
    .line 7
    iget-object v3, v1, Le6;->b:[I

    .line 8
    .line 9
    mul-int/lit8 v4, p1, 0x5

    .line 10
    .line 11
    add-int/lit8 v5, v4, 0x1

    .line 12
    .line 13
    aget v5, v2, v5

    .line 14
    .line 15
    const/high16 v6, 0x8000000

    .line 16
    .line 17
    and-int/2addr v5, v6

    .line 18
    const/4 v6, 0x1

    .line 19
    if-eqz v5, :cond_3

    .line 20
    .line 21
    aget p0, v2, v4

    .line 22
    .line 23
    invoke-virtual {v1, v2, p1}, Le6;->g([II)Ljava/lang/Object;

    .line 24
    .line 25
    .line 26
    move-result-object p2

    .line 27
    const/16 p3, 0xce

    .line 28
    .line 29
    if-ne p0, p3, :cond_2

    .line 30
    .line 31
    sget-object p0, Lm2;->b:Lf4;

    .line 32
    .line 33
    invoke-static {p2, p0}, Lm2;->a(Ljava/lang/Object;Ljava/lang/Object;)Z

    .line 34
    .line 35
    .line 36
    move-result p0

    .line 37
    if-eqz p0, :cond_2

    .line 38
    .line 39
    invoke-static {v3, p1}, Lf;->n([II)I

    .line 40
    .line 41
    .line 42
    move-result p0

    .line 43
    add-int/lit8 p2, p1, 0x1

    .line 44
    .line 45
    iget p3, v1, Le6;->c:I

    .line 46
    .line 47
    if-ge p2, p3, :cond_0

    .line 48
    .line 49
    mul-int/lit8 p2, p2, 0x5

    .line 50
    .line 51
    add-int/lit8 p2, p2, 0x4

    .line 52
    .line 53
    aget p2, v3, p2

    .line 54
    .line 55
    goto :goto_0

    .line 56
    :cond_0
    iget p2, v1, Le6;->e:I

    .line 57
    .line 58
    :goto_0
    if-ge p0, p2, :cond_1

    .line 59
    .line 60
    iget-object p2, v1, Le6;->d:[Ljava/lang/Object;

    .line 61
    .line 62
    aget-object p0, p2, p0

    .line 63
    .line 64
    :cond_1
    invoke-static {v3, p1}, Lf;->k([II)I

    .line 65
    .line 66
    .line 67
    move-result p0

    .line 68
    return p0

    .line 69
    :cond_2
    invoke-static {v3, p1}, Lf;->i([II)Z

    .line 70
    .line 71
    .line 72
    move-result p0

    .line 73
    if-nez p0, :cond_a

    .line 74
    .line 75
    invoke-static {v3, p1}, Lf;->k([II)I

    .line 76
    .line 77
    .line 78
    move-result p0

    .line 79
    return p0

    .line 80
    :cond_3
    invoke-static {v2, p1}, Lf;->b([II)Z

    .line 81
    .line 82
    .line 83
    move-result v2

    .line 84
    if-eqz v2, :cond_9

    .line 85
    .line 86
    add-int/lit8 v4, v4, 0x3

    .line 87
    .line 88
    aget v2, v3, v4

    .line 89
    .line 90
    add-int/2addr v2, p1

    .line 91
    add-int/lit8 v4, p1, 0x1

    .line 92
    .line 93
    const/4 v5, 0x0

    .line 94
    move v7, v5

    .line 95
    :goto_1
    if-ge v4, v2, :cond_8

    .line 96
    .line 97
    invoke-static {v3, v4}, Lf;->i([II)Z

    .line 98
    .line 99
    .line 100
    move-result v8

    .line 101
    if-eqz v8, :cond_4

    .line 102
    .line 103
    invoke-virtual {v0}, Lv0;->c()V

    .line 104
    .line 105
    .line 106
    invoke-virtual {v1, v4}, Le6;->f(I)Ljava/lang/Object;

    .line 107
    .line 108
    .line 109
    move-result-object v9

    .line 110
    invoke-virtual {v0}, Lv0;->c()V

    .line 111
    .line 112
    .line 113
    iget-object v10, v0, Lv0;->h:Lm5;

    .line 114
    .line 115
    iget-object v10, v10, Lm5;->a:Ljava/util/ArrayList;

    .line 116
    .line 117
    invoke-virtual {v10, v9}, Ljava/util/ArrayList;->add(Ljava/lang/Object;)Z

    .line 118
    .line 119
    .line 120
    goto :goto_2

    .line 121
    :cond_4
    if-eqz p2, :cond_5

    .line 122
    .line 123
    :goto_2
    move v9, v6

    .line 124
    goto :goto_3

    .line 125
    :cond_5
    move v9, v5

    .line 126
    :goto_3
    if-eqz v8, :cond_6

    .line 127
    .line 128
    move v10, v5

    .line 129
    goto :goto_4

    .line 130
    :cond_6
    add-int v10, p3, v7

    .line 131
    .line 132
    :goto_4
    invoke-static {p0, v4, v9, v10}, Lx0;->v(Lx0;IZI)I

    .line 133
    .line 134
    .line 135
    move-result v9

    .line 136
    add-int/2addr v7, v9

    .line 137
    if-eqz v8, :cond_7

    .line 138
    .line 139
    invoke-virtual {v0}, Lv0;->c()V

    .line 140
    .line 141
    .line 142
    invoke-virtual {v0}, Lv0;->a()V

    .line 143
    .line 144
    .line 145
    :cond_7
    mul-int/lit8 v8, v4, 0x5

    .line 146
    .line 147
    add-int/lit8 v8, v8, 0x3

    .line 148
    .line 149
    aget v8, v3, v8

    .line 150
    .line 151
    add-int/2addr v4, v8

    .line 152
    goto :goto_1

    .line 153
    :cond_8
    invoke-static {v3, p1}, Lf;->i([II)Z

    .line 154
    .line 155
    .line 156
    move-result p0

    .line 157
    if-nez p0, :cond_a

    .line 158
    .line 159
    return v7

    .line 160
    :cond_9
    invoke-static {v3, p1}, Lf;->i([II)Z

    .line 161
    .line 162
    .line 163
    move-result p0

    .line 164
    if-eqz p0, :cond_b

    .line 165
    .line 166
    :cond_a
    return v6

    .line 167
    :cond_b
    invoke-static {v3, p1}, Lf;->k([II)I

    .line 168
    .line 169
    .line 170
    move-result p0

    .line 171
    return p0
.end method


# virtual methods
.method public final A(ILjava/lang/Object;Lf5;)V
    .registers 31

    .line 1
    move-object/from16 v0, p0

    .line 2
    .line 3
    move/from16 v1, p1

    .line 4
    .line 5
    move-object/from16 v2, p2

    .line 6
    .line 7
    move-object/from16 v3, p3

    .line 8
    .line 9
    const/4 v4, -0x1

    .line 10
    invoke-static {v4}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    .line 11
    .line 12
    .line 13
    move-result-object v5

    .line 14
    iget v6, v0, Lx0;->i:I

    .line 15
    .line 16
    sget-object v7, Lt0;->a:Ld1;

    .line 17
    .line 18
    const/4 v8, 0x3

    .line 19
    if-nez v2, :cond_1

    .line 20
    .line 21
    if-eqz v3, :cond_0

    .line 22
    .line 23
    const/16 v9, 0xcf

    .line 24
    .line 25
    if-ne v1, v9, :cond_0

    .line 26
    .line 27
    invoke-virtual {v3, v7}, Lg5;->equals(Ljava/lang/Object;)Z

    .line 28
    .line 29
    .line 30
    move-result v9

    .line 31
    if-nez v9, :cond_0

    .line 32
    .line 33
    invoke-virtual {v3}, Lg5;->hashCode()I

    .line 34
    .line 35
    .line 36
    move-result v9

    .line 37
    iget v10, v0, Lx0;->D:I

    .line 38
    .line 39
    invoke-static {v10, v8}, Ljava/lang/Integer;->rotateLeft(II)I

    .line 40
    .line 41
    .line 42
    move-result v10

    .line 43
    xor-int/2addr v10, v9

    .line 44
    invoke-static {v10, v8}, Ljava/lang/Integer;->rotateLeft(II)I

    .line 45
    .line 46
    .line 47
    move-result v8

    .line 48
    xor-int/2addr v8, v6

    .line 49
    iput v8, v0, Lx0;->D:I

    .line 50
    .line 51
    goto :goto_1

    .line 52
    :cond_0
    iget v9, v0, Lx0;->D:I

    .line 53
    .line 54
    invoke-static {v9, v8}, Ljava/lang/Integer;->rotateLeft(II)I

    .line 55
    .line 56
    .line 57
    move-result v9

    .line 58
    xor-int/2addr v9, v1

    .line 59
    invoke-static {v9, v8}, Ljava/lang/Integer;->rotateLeft(II)I

    .line 60
    .line 61
    .line 62
    move-result v8

    .line 63
    xor-int/2addr v8, v6

    .line 64
    iput v8, v0, Lx0;->D:I

    .line 65
    .line 66
    goto :goto_1

    .line 67
    :cond_1
    instance-of v6, v2, Ljava/lang/Enum;

    .line 68
    .line 69
    if-eqz v6, :cond_2

    .line 70
    .line 71
    move-object v6, v2

    .line 72
    check-cast v6, Ljava/lang/Enum;

    .line 73
    .line 74
    invoke-virtual {v6}, Ljava/lang/Enum;->ordinal()I

    .line 75
    .line 76
    .line 77
    move-result v6

    .line 78
    :goto_0
    iget v9, v0, Lx0;->D:I

    .line 79
    .line 80
    invoke-static {v9, v8}, Ljava/lang/Integer;->rotateLeft(II)I

    .line 81
    .line 82
    .line 83
    move-result v9

    .line 84
    xor-int/2addr v9, v6

    .line 85
    invoke-static {v9, v8}, Ljava/lang/Integer;->rotateLeft(II)I

    .line 86
    .line 87
    .line 88
    move-result v6

    .line 89
    iput v6, v0, Lx0;->D:I

    .line 90
    .line 91
    goto :goto_1

    .line 92
    :cond_2
    invoke-virtual {v2}, Ljava/lang/Object;->hashCode()I

    .line 93
    .line 94
    .line 95
    move-result v6

    .line 96
    goto :goto_0

    .line 97
    :goto_1
    const/4 v6, 0x1

    .line 98
    if-nez v2, :cond_3

    .line 99
    .line 100
    iget v8, v0, Lx0;->i:I

    .line 101
    .line 102
    add-int/2addr v8, v6

    .line 103
    iput v8, v0, Lx0;->i:I

    .line 104
    .line 105
    :cond_3
    iget-boolean v8, v0, Lx0;->C:Z

    .line 106
    .line 107
    const/4 v9, -0x2

    .line 108
    const/4 v10, 0x0

    .line 109
    const/4 v11, 0x0

    .line 110
    if-eqz v8, :cond_8

    .line 111
    .line 112
    iget-object v8, v0, Lx0;->w:Le6;

    .line 113
    .line 114
    iget v12, v8, Le6;->k:I

    .line 115
    .line 116
    add-int/2addr v12, v6

    .line 117
    iput v12, v8, Le6;->k:I

    .line 118
    .line 119
    iget-object v6, v0, Lx0;->y:Lh6;

    .line 120
    .line 121
    iget v8, v6, Lh6;->t:I

    .line 122
    .line 123
    if-eqz v3, :cond_5

    .line 124
    .line 125
    if-nez v2, :cond_4

    .line 126
    .line 127
    move-object v2, v7

    .line 128
    :cond_4
    invoke-virtual {v6, v1, v2, v11, v3}, Lh6;->F(ILjava/lang/Object;ZLjava/lang/Object;)V

    .line 129
    .line 130
    .line 131
    goto :goto_2

    .line 132
    :cond_5
    if-nez v2, :cond_6

    .line 133
    .line 134
    move-object v2, v7

    .line 135
    :cond_6
    invoke-virtual {v6, v1, v2, v11, v7}, Lh6;->F(ILjava/lang/Object;ZLjava/lang/Object;)V

    .line 136
    .line 137
    .line 138
    :goto_2
    iget-object v2, v0, Lx0;->f:Le5;

    .line 139
    .line 140
    if-eqz v2, :cond_7

    .line 141
    .line 142
    new-instance v3, Ld3;

    .line 143
    .line 144
    sub-int/2addr v9, v8

    .line 145
    invoke-direct {v3, v1, v5, v9, v4}, Ld3;-><init>(ILjava/lang/Object;II)V

    .line 146
    .line 147
    .line 148
    iget v1, v0, Lx0;->g:I

    .line 149
    .line 150
    iget v5, v2, Le5;->b:I

    .line 151
    .line 152
    sub-int/2addr v1, v5

    .line 153
    iget-object v5, v2, Le5;->e:Lo3;

    .line 154
    .line 155
    new-instance v6, Lb2;

    .line 156
    .line 157
    invoke-direct {v6, v4, v1, v11}, Lb2;-><init>(III)V

    .line 158
    .line 159
    .line 160
    invoke-virtual {v5, v9, v6}, Lo3;->d(ILjava/lang/Object;)V

    .line 161
    .line 162
    .line 163
    iget-object v1, v2, Le5;->d:Ljava/util/ArrayList;

    .line 164
    .line 165
    invoke-virtual {v1, v3}, Ljava/util/ArrayList;->add(Ljava/lang/Object;)Z

    .line 166
    .line 167
    .line 168
    :cond_7
    invoke-virtual {v0, v11, v10}, Lx0;->m(ZLe5;)V

    .line 169
    .line 170
    .line 171
    return-void

    .line 172
    :cond_8
    iget-object v8, v0, Lx0;->f:Le5;

    .line 173
    .line 174
    if-nez v8, :cond_a

    .line 175
    .line 176
    iget-object v8, v0, Lx0;->w:Le6;

    .line 177
    .line 178
    invoke-virtual {v8}, Le6;->d()I

    .line 179
    .line 180
    .line 181
    move-result v8

    .line 182
    if-ne v8, v1, :cond_b

    .line 183
    .line 184
    iget-object v8, v0, Lx0;->w:Le6;

    .line 185
    .line 186
    iget v12, v8, Le6;->g:I

    .line 187
    .line 188
    iget v13, v8, Le6;->h:I

    .line 189
    .line 190
    if-ge v12, v13, :cond_9

    .line 191
    .line 192
    iget-object v13, v8, Le6;->b:[I

    .line 193
    .line 194
    invoke-virtual {v8, v13, v12}, Le6;->g([II)Ljava/lang/Object;

    .line 195
    .line 196
    .line 197
    move-result-object v8

    .line 198
    goto :goto_3

    .line 199
    :cond_9
    move-object v8, v10

    .line 200
    :goto_3
    invoke-static {v2, v8}, Lm2;->a(Ljava/lang/Object;Ljava/lang/Object;)Z

    .line 201
    .line 202
    .line 203
    move-result v8

    .line 204
    if-eqz v8, :cond_b

    .line 205
    .line 206
    invoke-virtual {v0, v11, v3}, Lx0;->B(ZLf5;)V

    .line 207
    .line 208
    .line 209
    :cond_a
    move-object/from16 v16, v10

    .line 210
    .line 211
    goto :goto_7

    .line 212
    :cond_b
    new-instance v8, Le5;

    .line 213
    .line 214
    iget-object v12, v0, Lx0;->w:Le6;

    .line 215
    .line 216
    iget-object v13, v12, Le6;->b:[I

    .line 217
    .line 218
    new-instance v14, Ljava/util/ArrayList;

    .line 219
    .line 220
    invoke-direct {v14}, Ljava/util/ArrayList;-><init>()V

    .line 221
    .line 222
    .line 223
    iget v15, v12, Le6;->k:I

    .line 224
    .line 225
    if-lez v15, :cond_c

    .line 226
    .line 227
    move-object/from16 v16, v10

    .line 228
    .line 229
    goto :goto_6

    .line 230
    :cond_c
    iget v15, v12, Le6;->g:I

    .line 231
    .line 232
    move-object/from16 v16, v10

    .line 233
    .line 234
    :goto_4
    iget v10, v12, Le6;->h:I

    .line 235
    .line 236
    if-ge v15, v10, :cond_e

    .line 237
    .line 238
    new-instance v10, Ld3;

    .line 239
    .line 240
    mul-int/lit8 v17, v15, 0x5

    .line 241
    .line 242
    aget v4, v13, v17

    .line 243
    .line 244
    invoke-virtual {v12, v13, v15}, Le6;->g([II)Ljava/lang/Object;

    .line 245
    .line 246
    .line 247
    move-result-object v6

    .line 248
    invoke-static {v13, v15}, Lf;->i([II)Z

    .line 249
    .line 250
    .line 251
    move-result v20

    .line 252
    if-eqz v20, :cond_d

    .line 253
    .line 254
    const/4 v9, 0x1

    .line 255
    goto :goto_5

    .line 256
    :cond_d
    invoke-static {v13, v15}, Lf;->k([II)I

    .line 257
    .line 258
    .line 259
    move-result v20

    .line 260
    move/from16 v9, v20

    .line 261
    .line 262
    :goto_5
    invoke-direct {v10, v4, v6, v15, v9}, Ld3;-><init>(ILjava/lang/Object;II)V

    .line 263
    .line 264
    .line 265
    invoke-virtual {v14, v10}, Ljava/util/ArrayList;->add(Ljava/lang/Object;)Z

    .line 266
    .line 267
    .line 268
    add-int/lit8 v17, v17, 0x3

    .line 269
    .line 270
    aget v4, v13, v17

    .line 271
    .line 272
    add-int/2addr v15, v4

    .line 273
    goto :goto_4

    .line 274
    :cond_e
    :goto_6
    iget v4, v0, Lx0;->g:I

    .line 275
    .line 276
    invoke-direct {v8, v14, v4}, Le5;-><init>(Ljava/util/ArrayList;I)V

    .line 277
    .line 278
    .line 279
    iput-object v8, v0, Lx0;->f:Le5;

    .line 280
    .line 281
    :goto_7
    iget-object v4, v0, Lx0;->f:Le5;

    .line 282
    .line 283
    if-eqz v4, :cond_38

    .line 284
    .line 285
    iget-object v6, v4, Le5;->d:Ljava/util/ArrayList;

    .line 286
    .line 287
    iget-object v8, v4, Le5;->e:Lo3;

    .line 288
    .line 289
    iget v9, v4, Le5;->b:I

    .line 290
    .line 291
    if-eqz v2, :cond_f

    .line 292
    .line 293
    new-instance v10, Lz2;

    .line 294
    .line 295
    invoke-static {v1}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    .line 296
    .line 297
    .line 298
    move-result-object v12

    .line 299
    invoke-direct {v10, v12, v2}, Lz2;-><init>(Ljava/lang/Object;Ljava/lang/Object;)V

    .line 300
    .line 301
    .line 302
    goto :goto_8

    .line 303
    :cond_f
    invoke-static {v1}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    .line 304
    .line 305
    .line 306
    move-result-object v10

    .line 307
    :goto_8
    iget-object v12, v4, Le5;->f:Le7;

    .line 308
    .line 309
    invoke-virtual {v12}, Le7;->a()Ljava/lang/Object;

    .line 310
    .line 311
    .line 312
    move-result-object v12

    .line 313
    check-cast v12, Lt3;

    .line 314
    .line 315
    iget-object v12, v12, Lt3;->a:Ls3;

    .line 316
    .line 317
    invoke-virtual {v12, v10}, Ls3;->d(Ljava/lang/Object;)Ljava/lang/Object;

    .line 318
    .line 319
    .line 320
    move-result-object v13

    .line 321
    if-eqz v13, :cond_13

    .line 322
    .line 323
    instance-of v14, v13, Ljava/util/List;

    .line 324
    .line 325
    if-eqz v14, :cond_12

    .line 326
    .line 327
    instance-of v14, v13, Lb3;

    .line 328
    .line 329
    if-eqz v14, :cond_10

    .line 330
    .line 331
    instance-of v14, v13, Lc3;

    .line 332
    .line 333
    if-eqz v14, :cond_12

    .line 334
    .line 335
    :cond_10
    invoke-static {v13}, Lk7;->a(Ljava/lang/Object;)Ljava/util/List;

    .line 336
    .line 337
    .line 338
    move-result-object v13

    .line 339
    invoke-interface {v13, v11}, Ljava/util/List;->remove(I)Ljava/lang/Object;

    .line 340
    .line 341
    .line 342
    move-result-object v14

    .line 343
    invoke-interface {v13}, Ljava/util/List;->isEmpty()Z

    .line 344
    .line 345
    .line 346
    move-result v13

    .line 347
    if-eqz v13, :cond_11

    .line 348
    .line 349
    invoke-virtual {v12, v10}, Ls3;->f(Ljava/lang/Object;)V

    .line 350
    .line 351
    .line 352
    :cond_11
    move-object v13, v14

    .line 353
    goto :goto_9

    .line 354
    :cond_12
    invoke-virtual {v12, v10}, Ls3;->f(Ljava/lang/Object;)V

    .line 355
    .line 356
    .line 357
    :goto_9
    invoke-virtual {v13}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 358
    .line 359
    .line 360
    goto :goto_a

    .line 361
    :cond_13
    move-object/from16 v13, v16

    .line 362
    .line 363
    :goto_a
    check-cast v13, Ld3;

    .line 364
    .line 365
    if-eqz v13, :cond_33

    .line 366
    .line 367
    iget v1, v13, Ld3;->c:I

    .line 368
    .line 369
    invoke-virtual {v6, v13}, Ljava/util/ArrayList;->add(Ljava/lang/Object;)Z

    .line 370
    .line 371
    .line 372
    invoke-virtual {v8, v1}, Lo3;->b(I)Ljava/lang/Object;

    .line 373
    .line 374
    .line 375
    move-result-object v2

    .line 376
    check-cast v2, Lb2;

    .line 377
    .line 378
    if-eqz v2, :cond_14

    .line 379
    .line 380
    iget v2, v2, Lb2;->b:I

    .line 381
    .line 382
    goto :goto_b

    .line 383
    :cond_14
    const/4 v2, -0x1

    .line 384
    :goto_b
    add-int/2addr v2, v9

    .line 385
    iput v2, v0, Lx0;->g:I

    .line 386
    .line 387
    invoke-virtual {v8, v1}, Lo3;->b(I)Ljava/lang/Object;

    .line 388
    .line 389
    .line 390
    move-result-object v2

    .line 391
    check-cast v2, Lb2;

    .line 392
    .line 393
    if-eqz v2, :cond_15

    .line 394
    .line 395
    iget v2, v2, Lb2;->a:I

    .line 396
    .line 397
    goto :goto_c

    .line 398
    :cond_15
    const/4 v2, -0x1

    .line 399
    :goto_c
    iget v4, v4, Le5;->c:I

    .line 400
    .line 401
    sub-int v5, v2, v4

    .line 402
    .line 403
    const/16 v15, 0x8

    .line 404
    .line 405
    const-wide/16 p1, 0x80

    .line 406
    .line 407
    if-le v2, v4, :cond_1b

    .line 408
    .line 409
    iget-object v6, v8, Lo3;->c:[Ljava/lang/Object;

    .line 410
    .line 411
    iget-object v7, v8, Lo3;->a:[J

    .line 412
    .line 413
    array-length v8, v7

    .line 414
    add-int/lit8 v8, v8, -0x2

    .line 415
    .line 416
    if-ltz v8, :cond_21

    .line 417
    .line 418
    move v9, v11

    .line 419
    const/4 v10, 0x7

    .line 420
    const-wide/16 v17, 0xff

    .line 421
    .line 422
    const-wide v22, -0x7f7f7f7f7f7f7f80L    # -2.937446524422997E-306

    .line 423
    .line 424
    .line 425
    .line 426
    .line 427
    :goto_d
    aget-wide v12, v7, v9

    .line 428
    .line 429
    move/from16 v20, v10

    .line 430
    .line 431
    not-long v10, v12

    .line 432
    shl-long v10, v10, v20

    .line 433
    .line 434
    and-long/2addr v10, v12

    .line 435
    and-long v10, v10, v22

    .line 436
    .line 437
    cmp-long v10, v10, v22

    .line 438
    .line 439
    if-eqz v10, :cond_1a

    .line 440
    .line 441
    sub-int v10, v9, v8

    .line 442
    .line 443
    not-int v10, v10

    .line 444
    ushr-int/lit8 v10, v10, 0x1f

    .line 445
    .line 446
    rsub-int/lit8 v10, v10, 0x8

    .line 447
    .line 448
    const/4 v11, 0x0

    .line 449
    :goto_e
    if-ge v11, v10, :cond_19

    .line 450
    .line 451
    and-long v24, v12, v17

    .line 452
    .line 453
    cmp-long v24, v24, p1

    .line 454
    .line 455
    if-gez v24, :cond_17

    .line 456
    .line 457
    shl-int/lit8 v24, v9, 0x3

    .line 458
    .line 459
    add-int v24, v24, v11

    .line 460
    .line 461
    aget-object v24, v6, v24

    .line 462
    .line 463
    move-object/from16 v14, v24

    .line 464
    .line 465
    check-cast v14, Lb2;

    .line 466
    .line 467
    move/from16 v24, v15

    .line 468
    .line 469
    iget v15, v14, Lb2;->a:I

    .line 470
    .line 471
    if-ne v15, v2, :cond_16

    .line 472
    .line 473
    iput v4, v14, Lb2;->a:I

    .line 474
    .line 475
    goto :goto_f

    .line 476
    :cond_16
    if-gt v4, v15, :cond_18

    .line 477
    .line 478
    if-ge v15, v2, :cond_18

    .line 479
    .line 480
    add-int/lit8 v15, v15, 0x1

    .line 481
    .line 482
    iput v15, v14, Lb2;->a:I

    .line 483
    .line 484
    goto :goto_f

    .line 485
    :cond_17
    move/from16 v24, v15

    .line 486
    .line 487
    :cond_18
    :goto_f
    shr-long v12, v12, v24

    .line 488
    .line 489
    add-int/lit8 v11, v11, 0x1

    .line 490
    .line 491
    move/from16 v15, v24

    .line 492
    .line 493
    goto :goto_e

    .line 494
    :cond_19
    move v11, v15

    .line 495
    if-ne v10, v11, :cond_21

    .line 496
    .line 497
    :cond_1a
    if-eq v9, v8, :cond_21

    .line 498
    .line 499
    add-int/lit8 v9, v9, 0x1

    .line 500
    .line 501
    move/from16 v10, v20

    .line 502
    .line 503
    const/16 v15, 0x8

    .line 504
    .line 505
    goto :goto_d

    .line 506
    :cond_1b
    const-wide/16 v17, 0xff

    .line 507
    .line 508
    const/16 v20, 0x7

    .line 509
    .line 510
    const-wide v22, -0x7f7f7f7f7f7f7f80L    # -2.937446524422997E-306

    .line 511
    .line 512
    .line 513
    .line 514
    .line 515
    if-le v4, v2, :cond_21

    .line 516
    .line 517
    iget-object v6, v8, Lo3;->c:[Ljava/lang/Object;

    .line 518
    .line 519
    iget-object v7, v8, Lo3;->a:[J

    .line 520
    .line 521
    array-length v8, v7

    .line 522
    add-int/lit8 v8, v8, -0x2

    .line 523
    .line 524
    if-ltz v8, :cond_21

    .line 525
    .line 526
    const/4 v14, 0x0

    .line 527
    :goto_10
    aget-wide v9, v7, v14

    .line 528
    .line 529
    not-long v11, v9

    .line 530
    shl-long v11, v11, v20

    .line 531
    .line 532
    and-long/2addr v11, v9

    .line 533
    and-long v11, v11, v22

    .line 534
    .line 535
    cmp-long v11, v11, v22

    .line 536
    .line 537
    if-eqz v11, :cond_20

    .line 538
    .line 539
    sub-int v11, v14, v8

    .line 540
    .line 541
    not-int v11, v11

    .line 542
    ushr-int/lit8 v11, v11, 0x1f

    .line 543
    .line 544
    const/16 v24, 0x8

    .line 545
    .line 546
    rsub-int/lit8 v15, v11, 0x8

    .line 547
    .line 548
    const/4 v11, 0x0

    .line 549
    :goto_11
    if-ge v11, v15, :cond_1f

    .line 550
    .line 551
    and-long v12, v9, v17

    .line 552
    .line 553
    cmp-long v12, v12, p1

    .line 554
    .line 555
    if-gez v12, :cond_1e

    .line 556
    .line 557
    shl-int/lit8 v12, v14, 0x3

    .line 558
    .line 559
    add-int/2addr v12, v11

    .line 560
    aget-object v12, v6, v12

    .line 561
    .line 562
    check-cast v12, Lb2;

    .line 563
    .line 564
    iget v13, v12, Lb2;->a:I

    .line 565
    .line 566
    if-ne v13, v2, :cond_1c

    .line 567
    .line 568
    iput v4, v12, Lb2;->a:I

    .line 569
    .line 570
    goto :goto_13

    .line 571
    :cond_1c
    move/from16 v26, v2

    .line 572
    .line 573
    add-int/lit8 v2, v26, 0x1

    .line 574
    .line 575
    if-gt v2, v13, :cond_1d

    .line 576
    .line 577
    if-ge v13, v4, :cond_1d

    .line 578
    .line 579
    add-int/lit8 v13, v13, -0x1

    .line 580
    .line 581
    iput v13, v12, Lb2;->a:I

    .line 582
    .line 583
    :cond_1d
    :goto_12
    const/16 v2, 0x8

    .line 584
    .line 585
    goto :goto_14

    .line 586
    :cond_1e
    :goto_13
    move/from16 v26, v2

    .line 587
    .line 588
    goto :goto_12

    .line 589
    :goto_14
    shr-long/2addr v9, v2

    .line 590
    add-int/lit8 v11, v11, 0x1

    .line 591
    .line 592
    move/from16 v2, v26

    .line 593
    .line 594
    goto :goto_11

    .line 595
    :cond_1f
    move/from16 v26, v2

    .line 596
    .line 597
    const/16 v2, 0x8

    .line 598
    .line 599
    if-ne v15, v2, :cond_21

    .line 600
    .line 601
    goto :goto_15

    .line 602
    :cond_20
    move/from16 v26, v2

    .line 603
    .line 604
    :goto_15
    if-eq v14, v8, :cond_21

    .line 605
    .line 606
    add-int/lit8 v14, v14, 0x1

    .line 607
    .line 608
    move/from16 v2, v26

    .line 609
    .line 610
    goto :goto_10

    .line 611
    :cond_21
    iget-object v2, v0, Lx0;->z:Lv0;

    .line 612
    .line 613
    iget v4, v2, Lv0;->f:I

    .line 614
    .line 615
    iget-object v6, v2, Lv0;->a:Lx0;

    .line 616
    .line 617
    iget-object v7, v6, Lx0;->w:Le6;

    .line 618
    .line 619
    iget v7, v7, Le6;->g:I

    .line 620
    .line 621
    sub-int v7, v1, v7

    .line 622
    .line 623
    add-int/2addr v7, v4

    .line 624
    iput v7, v2, Lv0;->f:I

    .line 625
    .line 626
    iget-object v4, v0, Lx0;->w:Le6;

    .line 627
    .line 628
    invoke-virtual {v4, v1}, Le6;->h(I)V

    .line 629
    .line 630
    .line 631
    if-lez v5, :cond_32

    .line 632
    .line 633
    const/4 v14, 0x0

    .line 634
    invoke-virtual {v2, v14}, Lv0;->d(Z)V

    .line 635
    .line 636
    .line 637
    iget-object v1, v2, Lv0;->d:Ll2;

    .line 638
    .line 639
    iget-object v4, v6, Lx0;->w:Le6;

    .line 640
    .line 641
    iget v6, v4, Le6;->c:I

    .line 642
    .line 643
    const-string v7, ")."

    .line 644
    .line 645
    const-string v8, " object arguments ("

    .line 646
    .line 647
    const-string v9, ") and "

    .line 648
    .line 649
    const-string v10, " int arguments ("

    .line 650
    .line 651
    const-string v11, ". Not all arguments were provided. Missing "

    .line 652
    .line 653
    const-string v12, "Error while pushing "

    .line 654
    .line 655
    const-string v13, ", "

    .line 656
    .line 657
    if-lez v6, :cond_2a

    .line 658
    .line 659
    iget v6, v4, Le6;->i:I

    .line 660
    .line 661
    const/4 v15, -0x2

    .line 662
    invoke-virtual {v1, v15}, Ll2;->a(I)I

    .line 663
    .line 664
    .line 665
    move-result v15

    .line 666
    if-eq v15, v6, :cond_2a

    .line 667
    .line 668
    iget-boolean v15, v2, Lv0;->c:Z

    .line 669
    .line 670
    if-nez v15, :cond_22

    .line 671
    .line 672
    iget-boolean v15, v2, Lv0;->e:Z

    .line 673
    .line 674
    if-eqz v15, :cond_22

    .line 675
    .line 676
    const/4 v14, 0x0

    .line 677
    invoke-virtual {v2, v14}, Lv0;->d(Z)V

    .line 678
    .line 679
    .line 680
    iget-object v15, v2, Lv0;->b:Ln;

    .line 681
    .line 682
    iget-object v15, v15, Ln;->c:Lz4;

    .line 683
    .line 684
    sget-object v14, Lm4;->c:Lm4;

    .line 685
    .line 686
    invoke-virtual {v15, v14}, Lz4;->i(Lx4;)V

    .line 687
    .line 688
    .line 689
    const/4 v14, 0x1

    .line 690
    iput-boolean v14, v2, Lv0;->c:Z

    .line 691
    .line 692
    :cond_22
    if-lez v6, :cond_2a

    .line 693
    .line 694
    invoke-virtual {v4, v6}, Le6;->a(I)Le;

    .line 695
    .line 696
    .line 697
    move-result-object v4

    .line 698
    invoke-virtual {v1, v6}, Ll2;->c(I)V

    .line 699
    .line 700
    .line 701
    const/4 v14, 0x0

    .line 702
    invoke-virtual {v2, v14}, Lv0;->d(Z)V

    .line 703
    .line 704
    .line 705
    iget-object v1, v2, Lv0;->b:Ln;

    .line 706
    .line 707
    iget-object v1, v1, Ln;->c:Lz4;

    .line 708
    .line 709
    sget-object v6, Ll4;->c:Ll4;

    .line 710
    .line 711
    iget v15, v6, Lx4;->b:I

    .line 712
    .line 713
    invoke-virtual {v1, v6}, Lz4;->j(Lx4;)V

    .line 714
    .line 715
    .line 716
    invoke-static {v1, v14, v4}, Lk7;->g(Lz4;ILjava/lang/Object;)V

    .line 717
    .line 718
    .line 719
    iget v4, v1, Lz4;->i:I

    .line 720
    .line 721
    iget v14, v6, Lx4;->a:I

    .line 722
    .line 723
    invoke-static {v14}, Lz4;->e(I)I

    .line 724
    .line 725
    .line 726
    move-result v0

    .line 727
    if-ne v4, v0, :cond_23

    .line 728
    .line 729
    iget v0, v1, Lz4;->j:I

    .line 730
    .line 731
    invoke-static {v15}, Lz4;->e(I)I

    .line 732
    .line 733
    .line 734
    move-result v4

    .line 735
    if-ne v0, v4, :cond_23

    .line 736
    .line 737
    const/4 v0, 0x1

    .line 738
    iput-boolean v0, v2, Lv0;->c:Z

    .line 739
    .line 740
    goto :goto_18

    .line 741
    :cond_23
    const/4 v0, 0x1

    .line 742
    new-instance v2, Ljava/lang/StringBuilder;

    .line 743
    .line 744
    invoke-direct {v2}, Ljava/lang/StringBuilder;-><init>()V

    .line 745
    .line 746
    .line 747
    const/4 v3, 0x0

    .line 748
    const/4 v4, 0x0

    .line 749
    :goto_16
    if-ge v3, v14, :cond_26

    .line 750
    .line 751
    shl-int v5, v0, v3

    .line 752
    .line 753
    iget v0, v1, Lz4;->i:I

    .line 754
    .line 755
    and-int/2addr v5, v0

    .line 756
    if-eqz v5, :cond_25

    .line 757
    .line 758
    if-lez v4, :cond_24

    .line 759
    .line 760
    invoke-virtual {v2, v13}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 761
    .line 762
    .line 763
    :cond_24
    invoke-virtual {v6, v3}, Lx4;->b(I)Ljava/lang/String;

    .line 764
    .line 765
    .line 766
    move-result-object v0

    .line 767
    invoke-virtual {v2, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 768
    .line 769
    .line 770
    add-int/lit8 v4, v4, 0x1

    .line 771
    .line 772
    :cond_25
    add-int/lit8 v3, v3, 0x1

    .line 773
    .line 774
    const/4 v0, 0x1

    .line 775
    goto :goto_16

    .line 776
    :cond_26
    invoke-virtual {v2}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 777
    .line 778
    .line 779
    move-result-object v0

    .line 780
    new-instance v2, Ljava/lang/StringBuilder;

    .line 781
    .line 782
    invoke-direct {v2}, Ljava/lang/StringBuilder;-><init>()V

    .line 783
    .line 784
    .line 785
    const/4 v3, 0x0

    .line 786
    const/4 v5, 0x0

    .line 787
    :goto_17
    if-ge v3, v15, :cond_29

    .line 788
    .line 789
    const/16 v19, 0x1

    .line 790
    .line 791
    shl-int v14, v19, v3

    .line 792
    .line 793
    move/from16 p0, v14

    .line 794
    .line 795
    iget v14, v1, Lz4;->j:I

    .line 796
    .line 797
    and-int v14, p0, v14

    .line 798
    .line 799
    if-eqz v14, :cond_28

    .line 800
    .line 801
    if-lez v4, :cond_27

    .line 802
    .line 803
    invoke-virtual {v2, v13}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 804
    .line 805
    .line 806
    :cond_27
    invoke-virtual {v6, v3}, Ll4;->c(I)Ljava/lang/String;

    .line 807
    .line 808
    .line 809
    move-result-object v14

    .line 810
    invoke-virtual {v2, v14}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 811
    .line 812
    .line 813
    add-int/lit8 v5, v5, 0x1

    .line 814
    .line 815
    :cond_28
    add-int/lit8 v3, v3, 0x1

    .line 816
    .line 817
    goto :goto_17

    .line 818
    :cond_29
    invoke-virtual {v2}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 819
    .line 820
    .line 821
    move-result-object v1

    .line 822
    new-instance v2, Ljava/lang/StringBuilder;

    .line 823
    .line 824
    invoke-direct {v2, v12}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 825
    .line 826
    .line 827
    invoke-virtual {v2, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 828
    .line 829
    .line 830
    invoke-virtual {v2, v11}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 831
    .line 832
    .line 833
    invoke-virtual {v2, v4}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 834
    .line 835
    .line 836
    invoke-virtual {v2, v10}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 837
    .line 838
    .line 839
    invoke-static {v2, v0, v9, v5, v8}, Lw0;->c(Ljava/lang/StringBuilder;Ljava/lang/String;Ljava/lang/String;ILjava/lang/String;)V

    .line 840
    .line 841
    .line 842
    invoke-static {v2, v1, v7}, Lw0;->b(Ljava/lang/StringBuilder;Ljava/lang/String;Ljava/lang/String;)V

    .line 843
    .line 844
    .line 845
    throw v16

    .line 846
    :cond_2a
    :goto_18
    iget-object v0, v2, Lv0;->b:Ln;

    .line 847
    .line 848
    iget-object v0, v0, Ln;->c:Lz4;

    .line 849
    .line 850
    sget-object v1, Lp4;->c:Lp4;

    .line 851
    .line 852
    iget v2, v1, Lx4;->b:I

    .line 853
    .line 854
    invoke-virtual {v0, v1}, Lz4;->j(Lx4;)V

    .line 855
    .line 856
    .line 857
    const/4 v14, 0x0

    .line 858
    invoke-static {v0, v14, v5}, Lk7;->f(Lz4;II)V

    .line 859
    .line 860
    .line 861
    iget v4, v0, Lz4;->i:I

    .line 862
    .line 863
    iget v5, v1, Lx4;->a:I

    .line 864
    .line 865
    invoke-static {v5}, Lz4;->e(I)I

    .line 866
    .line 867
    .line 868
    move-result v6

    .line 869
    if-ne v4, v6, :cond_2b

    .line 870
    .line 871
    iget v4, v0, Lz4;->j:I

    .line 872
    .line 873
    invoke-static {v2}, Lz4;->e(I)I

    .line 874
    .line 875
    .line 876
    move-result v6

    .line 877
    if-eq v4, v6, :cond_32

    .line 878
    .line 879
    :cond_2b
    new-instance v3, Ljava/lang/StringBuilder;

    .line 880
    .line 881
    invoke-direct {v3}, Ljava/lang/StringBuilder;-><init>()V

    .line 882
    .line 883
    .line 884
    const/4 v4, 0x0

    .line 885
    const/4 v6, 0x0

    .line 886
    :goto_19
    if-ge v4, v5, :cond_2e

    .line 887
    .line 888
    const/16 v19, 0x1

    .line 889
    .line 890
    shl-int v15, v19, v4

    .line 891
    .line 892
    iget v14, v0, Lz4;->i:I

    .line 893
    .line 894
    and-int/2addr v15, v14

    .line 895
    if-eqz v15, :cond_2d

    .line 896
    .line 897
    if-lez v6, :cond_2c

    .line 898
    .line 899
    invoke-virtual {v3, v13}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 900
    .line 901
    .line 902
    :cond_2c
    invoke-virtual {v1, v4}, Lp4;->b(I)Ljava/lang/String;

    .line 903
    .line 904
    .line 905
    move-result-object v14

    .line 906
    invoke-virtual {v3, v14}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 907
    .line 908
    .line 909
    add-int/lit8 v6, v6, 0x1

    .line 910
    .line 911
    :cond_2d
    add-int/lit8 v4, v4, 0x1

    .line 912
    .line 913
    goto :goto_19

    .line 914
    :cond_2e
    invoke-virtual {v3}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 915
    .line 916
    .line 917
    move-result-object v3

    .line 918
    new-instance v4, Ljava/lang/StringBuilder;

    .line 919
    .line 920
    invoke-direct {v4}, Ljava/lang/StringBuilder;-><init>()V

    .line 921
    .line 922
    .line 923
    const/4 v5, 0x0

    .line 924
    const/4 v14, 0x0

    .line 925
    :goto_1a
    if-ge v5, v2, :cond_31

    .line 926
    .line 927
    const/16 v19, 0x1

    .line 928
    .line 929
    shl-int v15, v19, v5

    .line 930
    .line 931
    move/from16 v17, v2

    .line 932
    .line 933
    iget v2, v0, Lz4;->j:I

    .line 934
    .line 935
    and-int/2addr v15, v2

    .line 936
    if-eqz v15, :cond_30

    .line 937
    .line 938
    if-lez v6, :cond_2f

    .line 939
    .line 940
    invoke-virtual {v4, v13}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 941
    .line 942
    .line 943
    :cond_2f
    invoke-virtual {v1, v5}, Lx4;->c(I)Ljava/lang/String;

    .line 944
    .line 945
    .line 946
    move-result-object v2

    .line 947
    invoke-virtual {v4, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 948
    .line 949
    .line 950
    add-int/lit8 v14, v14, 0x1

    .line 951
    .line 952
    :cond_30
    add-int/lit8 v5, v5, 0x1

    .line 953
    .line 954
    move/from16 v2, v17

    .line 955
    .line 956
    goto :goto_1a

    .line 957
    :cond_31
    invoke-virtual {v4}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 958
    .line 959
    .line 960
    move-result-object v0

    .line 961
    new-instance v2, Ljava/lang/StringBuilder;

    .line 962
    .line 963
    invoke-direct {v2, v12}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 964
    .line 965
    .line 966
    invoke-virtual {v2, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 967
    .line 968
    .line 969
    invoke-virtual {v2, v11}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 970
    .line 971
    .line 972
    invoke-virtual {v2, v6}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 973
    .line 974
    .line 975
    invoke-virtual {v2, v10}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 976
    .line 977
    .line 978
    invoke-static {v2, v3, v9, v14, v8}, Lw0;->c(Ljava/lang/StringBuilder;Ljava/lang/String;Ljava/lang/String;ILjava/lang/String;)V

    .line 979
    .line 980
    .line 981
    invoke-static {v2, v0, v7}, Lw0;->b(Ljava/lang/StringBuilder;Ljava/lang/String;Ljava/lang/String;)V

    .line 982
    .line 983
    .line 984
    throw v16

    .line 985
    :cond_32
    const/4 v14, 0x0

    .line 986
    move-object/from16 v0, p0

    .line 987
    .line 988
    invoke-virtual {v0, v14, v3}, Lx0;->B(ZLf5;)V

    .line 989
    .line 990
    .line 991
    const/4 v14, 0x0

    .line 992
    goto :goto_1c

    .line 993
    :cond_33
    iget-object v4, v0, Lx0;->w:Le6;

    .line 994
    .line 995
    iget v10, v4, Le6;->k:I

    .line 996
    .line 997
    const/4 v11, 0x1

    .line 998
    add-int/2addr v10, v11

    .line 999
    iput v10, v4, Le6;->k:I

    .line 1000
    .line 1001
    iput-boolean v11, v0, Lx0;->C:Z

    .line 1002
    .line 1003
    iget-object v4, v0, Lx0;->y:Lh6;

    .line 1004
    .line 1005
    iget-boolean v4, v4, Lh6;->w:Z

    .line 1006
    .line 1007
    if-eqz v4, :cond_34

    .line 1008
    .line 1009
    iget-object v4, v0, Lx0;->x:Lf6;

    .line 1010
    .line 1011
    invoke-virtual {v4}, Lf6;->c()Lh6;

    .line 1012
    .line 1013
    .line 1014
    move-result-object v4

    .line 1015
    iput-object v4, v0, Lx0;->y:Lh6;

    .line 1016
    .line 1017
    invoke-virtual {v4}, Lh6;->C()V

    .line 1018
    .line 1019
    .line 1020
    :cond_34
    iget-object v4, v0, Lx0;->y:Lh6;

    .line 1021
    .line 1022
    invoke-virtual {v4}, Lh6;->d()V

    .line 1023
    .line 1024
    .line 1025
    iget-object v4, v0, Lx0;->y:Lh6;

    .line 1026
    .line 1027
    iget v10, v4, Lh6;->t:I

    .line 1028
    .line 1029
    if-eqz v3, :cond_36

    .line 1030
    .line 1031
    if-nez v2, :cond_35

    .line 1032
    .line 1033
    move-object v2, v7

    .line 1034
    :cond_35
    const/4 v14, 0x0

    .line 1035
    invoke-virtual {v4, v1, v2, v14, v3}, Lh6;->F(ILjava/lang/Object;ZLjava/lang/Object;)V

    .line 1036
    .line 1037
    .line 1038
    goto :goto_1b

    .line 1039
    :cond_36
    const/4 v14, 0x0

    .line 1040
    if-nez v2, :cond_37

    .line 1041
    .line 1042
    move-object v2, v7

    .line 1043
    :cond_37
    invoke-virtual {v4, v1, v2, v14, v7}, Lh6;->F(ILjava/lang/Object;ZLjava/lang/Object;)V

    .line 1044
    .line 1045
    .line 1046
    :goto_1b
    iget-object v2, v0, Lx0;->y:Lh6;

    .line 1047
    .line 1048
    invoke-virtual {v2, v10}, Lh6;->b(I)Le;

    .line 1049
    .line 1050
    .line 1051
    move-result-object v2

    .line 1052
    iput-object v2, v0, Lx0;->A:Le;

    .line 1053
    .line 1054
    new-instance v2, Ld3;

    .line 1055
    .line 1056
    const/16 v21, -0x2

    .line 1057
    .line 1058
    rsub-int/lit8 v3, v10, -0x2

    .line 1059
    .line 1060
    const/4 v4, -0x1

    .line 1061
    invoke-direct {v2, v1, v5, v3, v4}, Ld3;-><init>(ILjava/lang/Object;II)V

    .line 1062
    .line 1063
    .line 1064
    iget v1, v0, Lx0;->g:I

    .line 1065
    .line 1066
    sub-int/2addr v1, v9

    .line 1067
    new-instance v5, Lb2;

    .line 1068
    .line 1069
    invoke-direct {v5, v4, v1, v14}, Lb2;-><init>(III)V

    .line 1070
    .line 1071
    .line 1072
    invoke-virtual {v8, v3, v5}, Lo3;->d(ILjava/lang/Object;)V

    .line 1073
    .line 1074
    .line 1075
    invoke-virtual {v6, v2}, Ljava/util/ArrayList;->add(Ljava/lang/Object;)Z

    .line 1076
    .line 1077
    .line 1078
    new-instance v10, Le5;

    .line 1079
    .line 1080
    new-instance v1, Ljava/util/ArrayList;

    .line 1081
    .line 1082
    invoke-direct {v1}, Ljava/util/ArrayList;-><init>()V

    .line 1083
    .line 1084
    .line 1085
    iget v2, v0, Lx0;->g:I

    .line 1086
    .line 1087
    invoke-direct {v10, v1, v2}, Le5;-><init>(Ljava/util/ArrayList;I)V

    .line 1088
    .line 1089
    .line 1090
    goto :goto_1d

    .line 1091
    :cond_38
    move v14, v11

    .line 1092
    :goto_1c
    move-object/from16 v10, v16

    .line 1093
    .line 1094
    :goto_1d
    invoke-virtual {v0, v14, v10}, Lx0;->m(ZLe5;)V

    .line 1095
    .line 1096
    .line 1097
    return-void
.end method

.method public final B(ZLf5;)V
    .registers 13

    .line 1
    const/4 v0, 0x0

    .line 2
    if-eqz p1, :cond_2

    .line 3
    .line 4
    iget-object p0, p0, Lx0;->w:Le6;

    .line 5
    .line 6
    iget p1, p0, Le6;->k:I

    .line 7
    .line 8
    if-gtz p1, :cond_1

    .line 9
    .line 10
    iget-object p1, p0, Le6;->b:[I

    .line 11
    .line 12
    iget p2, p0, Le6;->g:I

    .line 13
    .line 14
    invoke-static {p1, p2}, Lf;->i([II)Z

    .line 15
    .line 16
    .line 17
    move-result p1

    .line 18
    if-eqz p1, :cond_0

    .line 19
    .line 20
    invoke-virtual {p0}, Le6;->k()V

    .line 21
    .line 22
    .line 23
    return-void

    .line 24
    :cond_0
    const-string p0, "Expected a node group"

    .line 25
    .line 26
    invoke-static {p0}, Lf;->o(Ljava/lang/String;)V

    .line 27
    .line 28
    .line 29
    throw v0

    .line 30
    :cond_1
    return-void

    .line 31
    :cond_2
    if-eqz p2, :cond_b

    .line 32
    .line 33
    iget-object p1, p0, Lx0;->w:Le6;

    .line 34
    .line 35
    iget v1, p1, Le6;->g:I

    .line 36
    .line 37
    iget v2, p1, Le6;->h:I

    .line 38
    .line 39
    const/4 v3, 0x0

    .line 40
    if-ge v1, v2, :cond_3

    .line 41
    .line 42
    iget-object v2, p1, Le6;->b:[I

    .line 43
    .line 44
    invoke-virtual {p1, v2, v1}, Le6;->b([II)Ljava/lang/Object;

    .line 45
    .line 46
    .line 47
    move-result-object p1

    .line 48
    goto :goto_0

    .line 49
    :cond_3
    invoke-static {v3}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    .line 50
    .line 51
    .line 52
    move-result-object p1

    .line 53
    :goto_0
    if-eq p1, p2, :cond_b

    .line 54
    .line 55
    iget-object p1, p0, Lx0;->z:Lv0;

    .line 56
    .line 57
    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 58
    .line 59
    .line 60
    invoke-virtual {p1, v3}, Lv0;->d(Z)V

    .line 61
    .line 62
    .line 63
    iget-object p1, p1, Lv0;->b:Ln;

    .line 64
    .line 65
    iget-object p1, p1, Ln;->c:Lz4;

    .line 66
    .line 67
    sget-object v1, Lv4;->c:Lv4;

    .line 68
    .line 69
    iget v2, v1, Lx4;->b:I

    .line 70
    .line 71
    invoke-virtual {p1, v1}, Lz4;->j(Lx4;)V

    .line 72
    .line 73
    .line 74
    invoke-static {p1, v3, p2}, Lk7;->g(Lz4;ILjava/lang/Object;)V

    .line 75
    .line 76
    .line 77
    iget p2, p1, Lz4;->i:I

    .line 78
    .line 79
    iget v4, v1, Lx4;->a:I

    .line 80
    .line 81
    invoke-static {v4}, Lz4;->e(I)I

    .line 82
    .line 83
    .line 84
    move-result v5

    .line 85
    if-ne p2, v5, :cond_4

    .line 86
    .line 87
    iget p2, p1, Lz4;->j:I

    .line 88
    .line 89
    invoke-static {v2}, Lz4;->e(I)I

    .line 90
    .line 91
    .line 92
    move-result v5

    .line 93
    if-eq p2, v5, :cond_b

    .line 94
    .line 95
    :cond_4
    new-instance p0, Ljava/lang/StringBuilder;

    .line 96
    .line 97
    invoke-direct {p0}, Ljava/lang/StringBuilder;-><init>()V

    .line 98
    .line 99
    .line 100
    move p2, v3

    .line 101
    move v5, p2

    .line 102
    :goto_1
    const/4 v6, 0x1

    .line 103
    const-string v7, ", "

    .line 104
    .line 105
    if-ge p2, v4, :cond_7

    .line 106
    .line 107
    shl-int/2addr v6, p2

    .line 108
    iget v8, p1, Lz4;->i:I

    .line 109
    .line 110
    and-int/2addr v6, v8

    .line 111
    if-eqz v6, :cond_6

    .line 112
    .line 113
    if-lez v5, :cond_5

    .line 114
    .line 115
    invoke-virtual {p0, v7}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 116
    .line 117
    .line 118
    :cond_5
    invoke-virtual {v1, p2}, Lx4;->b(I)Ljava/lang/String;

    .line 119
    .line 120
    .line 121
    move-result-object v6

    .line 122
    invoke-virtual {p0, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 123
    .line 124
    .line 125
    add-int/lit8 v5, v5, 0x1

    .line 126
    .line 127
    :cond_6
    add-int/lit8 p2, p2, 0x1

    .line 128
    .line 129
    goto :goto_1

    .line 130
    :cond_7
    invoke-virtual {p0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 131
    .line 132
    .line 133
    move-result-object p0

    .line 134
    new-instance p2, Ljava/lang/StringBuilder;

    .line 135
    .line 136
    invoke-direct {p2}, Ljava/lang/StringBuilder;-><init>()V

    .line 137
    .line 138
    .line 139
    move v4, v3

    .line 140
    :goto_2
    if-ge v3, v2, :cond_a

    .line 141
    .line 142
    shl-int v8, v6, v3

    .line 143
    .line 144
    iget v9, p1, Lz4;->j:I

    .line 145
    .line 146
    and-int/2addr v8, v9

    .line 147
    if-eqz v8, :cond_9

    .line 148
    .line 149
    if-lez v5, :cond_8

    .line 150
    .line 151
    invoke-virtual {p2, v7}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 152
    .line 153
    .line 154
    :cond_8
    invoke-virtual {v1, v3}, Lv4;->c(I)Ljava/lang/String;

    .line 155
    .line 156
    .line 157
    move-result-object v8

    .line 158
    invoke-virtual {p2, v8}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 159
    .line 160
    .line 161
    add-int/lit8 v4, v4, 0x1

    .line 162
    .line 163
    :cond_9
    add-int/lit8 v3, v3, 0x1

    .line 164
    .line 165
    goto :goto_2

    .line 166
    :cond_a
    invoke-virtual {p2}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 167
    .line 168
    .line 169
    move-result-object p1

    .line 170
    new-instance p2, Ljava/lang/StringBuilder;

    .line 171
    .line 172
    const-string v2, "Error while pushing "

    .line 173
    .line 174
    invoke-direct {p2, v2}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 175
    .line 176
    .line 177
    invoke-virtual {p2, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 178
    .line 179
    .line 180
    const-string v1, ". Not all arguments were provided. Missing "

    .line 181
    .line 182
    invoke-virtual {p2, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 183
    .line 184
    .line 185
    invoke-virtual {p2, v5}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 186
    .line 187
    .line 188
    const-string v1, " int arguments ("

    .line 189
    .line 190
    invoke-virtual {p2, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 191
    .line 192
    .line 193
    const-string v1, ") and "

    .line 194
    .line 195
    const-string v2, " object arguments ("

    .line 196
    .line 197
    invoke-static {p2, p0, v1, v4, v2}, Lw0;->c(Ljava/lang/StringBuilder;Ljava/lang/String;Ljava/lang/String;ILjava/lang/String;)V

    .line 198
    .line 199
    .line 200
    const-string p0, ")."

    .line 201
    .line 202
    invoke-static {p2, p1, p0}, Lw0;->b(Ljava/lang/StringBuilder;Ljava/lang/String;Ljava/lang/String;)V

    .line 203
    .line 204
    .line 205
    throw v0

    .line 206
    :cond_b
    iget-object p0, p0, Lx0;->w:Le6;

    .line 207
    .line 208
    invoke-virtual {p0}, Le6;->k()V

    .line 209
    .line 210
    .line 211
    return-void
.end method

.method public final C(I)V
    .registers 11

    .line 1
    iget-object v0, p0, Lx0;->f:Le5;

    .line 2
    .line 3
    const/4 v1, 0x0

    .line 4
    if-eqz v0, :cond_0

    .line 5
    .line 6
    invoke-virtual {p0, p1, v1, v1}, Lx0;->A(ILjava/lang/Object;Lf5;)V

    .line 7
    .line 8
    .line 9
    return-void

    .line 10
    :cond_0
    iget v0, p0, Lx0;->i:I

    .line 11
    .line 12
    iget v2, p0, Lx0;->D:I

    .line 13
    .line 14
    const/4 v3, 0x3

    .line 15
    invoke-static {v2, v3}, Ljava/lang/Integer;->rotateLeft(II)I

    .line 16
    .line 17
    .line 18
    move-result v2

    .line 19
    xor-int/2addr v2, p1

    .line 20
    invoke-static {v2, v3}, Ljava/lang/Integer;->rotateLeft(II)I

    .line 21
    .line 22
    .line 23
    move-result v2

    .line 24
    xor-int/2addr v2, v0

    .line 25
    iput v2, p0, Lx0;->D:I

    .line 26
    .line 27
    iget v0, p0, Lx0;->i:I

    .line 28
    .line 29
    const/4 v2, 0x1

    .line 30
    add-int/2addr v0, v2

    .line 31
    iput v0, p0, Lx0;->i:I

    .line 32
    .line 33
    iget-object v0, p0, Lx0;->w:Le6;

    .line 34
    .line 35
    iget-boolean v3, p0, Lx0;->C:Z

    .line 36
    .line 37
    sget-object v4, Lt0;->a:Ld1;

    .line 38
    .line 39
    const/4 v5, 0x0

    .line 40
    if-eqz v3, :cond_1

    .line 41
    .line 42
    iget v3, v0, Le6;->k:I

    .line 43
    .line 44
    add-int/2addr v3, v2

    .line 45
    iput v3, v0, Le6;->k:I

    .line 46
    .line 47
    iget-object v0, p0, Lx0;->y:Lh6;

    .line 48
    .line 49
    invoke-virtual {v0, p1, v4, v5, v4}, Lh6;->F(ILjava/lang/Object;ZLjava/lang/Object;)V

    .line 50
    .line 51
    .line 52
    invoke-virtual {p0, v5, v1}, Lx0;->m(ZLe5;)V

    .line 53
    .line 54
    .line 55
    return-void

    .line 56
    :cond_1
    invoke-virtual {v0}, Le6;->d()I

    .line 57
    .line 58
    .line 59
    move-result v3

    .line 60
    if-ne v3, p1, :cond_3

    .line 61
    .line 62
    iget v3, v0, Le6;->g:I

    .line 63
    .line 64
    iget v6, v0, Le6;->h:I

    .line 65
    .line 66
    if-ge v3, v6, :cond_2

    .line 67
    .line 68
    iget-object v6, v0, Le6;->b:[I

    .line 69
    .line 70
    invoke-static {v6, v3}, Lf;->g([II)Z

    .line 71
    .line 72
    .line 73
    move-result v3

    .line 74
    if-nez v3, :cond_3

    .line 75
    .line 76
    :cond_2
    invoke-virtual {v0}, Le6;->k()V

    .line 77
    .line 78
    .line 79
    invoke-virtual {p0, v5, v1}, Lx0;->m(ZLe5;)V

    .line 80
    .line 81
    .line 82
    return-void

    .line 83
    :cond_3
    iget v3, v0, Le6;->k:I

    .line 84
    .line 85
    if-gtz v3, :cond_4

    .line 86
    .line 87
    iget v3, v0, Le6;->g:I

    .line 88
    .line 89
    iget v6, v0, Le6;->h:I

    .line 90
    .line 91
    if-eq v3, v6, :cond_4

    .line 92
    .line 93
    iget v6, p0, Lx0;->g:I

    .line 94
    .line 95
    invoke-virtual {p0}, Lx0;->s()V

    .line 96
    .line 97
    .line 98
    invoke-virtual {v0}, Le6;->i()I

    .line 99
    .line 100
    .line 101
    move-result v7

    .line 102
    iget-object v8, p0, Lx0;->z:Lv0;

    .line 103
    .line 104
    invoke-virtual {v8, v6, v7}, Lv0;->e(II)V

    .line 105
    .line 106
    .line 107
    iget-object v6, p0, Lx0;->m:Ljava/util/ArrayList;

    .line 108
    .line 109
    iget v7, v0, Le6;->g:I

    .line 110
    .line 111
    invoke-static {v6, v3, v7}, Lm2;->j(Ljava/util/ArrayList;II)V

    .line 112
    .line 113
    .line 114
    :cond_4
    iget v3, v0, Le6;->k:I

    .line 115
    .line 116
    add-int/2addr v3, v2

    .line 117
    iput v3, v0, Le6;->k:I

    .line 118
    .line 119
    iput-boolean v2, p0, Lx0;->C:Z

    .line 120
    .line 121
    iget-object v0, p0, Lx0;->y:Lh6;

    .line 122
    .line 123
    iget-boolean v0, v0, Lh6;->w:Z

    .line 124
    .line 125
    if-eqz v0, :cond_5

    .line 126
    .line 127
    iget-object v0, p0, Lx0;->x:Lf6;

    .line 128
    .line 129
    invoke-virtual {v0}, Lf6;->c()Lh6;

    .line 130
    .line 131
    .line 132
    move-result-object v0

    .line 133
    iput-object v0, p0, Lx0;->y:Lh6;

    .line 134
    .line 135
    invoke-virtual {v0}, Lh6;->C()V

    .line 136
    .line 137
    .line 138
    :cond_5
    iget-object v0, p0, Lx0;->y:Lh6;

    .line 139
    .line 140
    invoke-virtual {v0}, Lh6;->d()V

    .line 141
    .line 142
    .line 143
    iget v2, v0, Lh6;->t:I

    .line 144
    .line 145
    invoke-virtual {v0, p1, v4, v5, v4}, Lh6;->F(ILjava/lang/Object;ZLjava/lang/Object;)V

    .line 146
    .line 147
    .line 148
    invoke-virtual {v0, v2}, Lh6;->b(I)Le;

    .line 149
    .line 150
    .line 151
    move-result-object p1

    .line 152
    iput-object p1, p0, Lx0;->A:Le;

    .line 153
    .line 154
    invoke-virtual {p0, v5, v1}, Lx0;->m(ZLe5;)V

    .line 155
    .line 156
    .line 157
    return-void
.end method

.method public final D(I)Lx0;
    .registers 6

    .line 1
    invoke-virtual {p0, p1}, Lx0;->C(I)V

    .line 2
    .line 3
    .line 4
    iget-boolean p1, p0, Lx0;->C:Z

    .line 5
    .line 6
    iget-object v0, p0, Lx0;->u:Lm5;

    .line 7
    .line 8
    iget-object v1, p0, Lx0;->d:Lb1;

    .line 9
    .line 10
    if-eqz p1, :cond_0

    .line 11
    .line 12
    new-instance p1, Lo5;

    .line 13
    .line 14
    invoke-direct {p1, v1}, Lo5;-><init>(Lb1;)V

    .line 15
    .line 16
    .line 17
    iget-object v0, v0, Lm5;->a:Ljava/util/ArrayList;

    .line 18
    .line 19
    invoke-virtual {v0, p1}, Ljava/util/ArrayList;->add(Ljava/lang/Object;)Z

    .line 20
    .line 21
    .line 22
    invoke-virtual {p0, p1}, Lx0;->I(Ljava/lang/Object;)V

    .line 23
    .line 24
    .line 25
    iget v0, p0, Lx0;->r:I

    .line 26
    .line 27
    iput v0, p1, Lo5;->e:I

    .line 28
    .line 29
    iget v0, p1, Lo5;->a:I

    .line 30
    .line 31
    and-int/lit8 v0, v0, -0x11

    .line 32
    .line 33
    iput v0, p1, Lo5;->a:I

    .line 34
    .line 35
    return-object p0

    .line 36
    :cond_0
    iget-object p1, p0, Lx0;->w:Le6;

    .line 37
    .line 38
    iget p1, p1, Le6;->i:I

    .line 39
    .line 40
    iget-object v2, p0, Lx0;->m:Ljava/util/ArrayList;

    .line 41
    .line 42
    invoke-static {v2, p1}, Lm2;->d(Ljava/util/ArrayList;I)I

    .line 43
    .line 44
    .line 45
    move-result p1

    .line 46
    if-ltz p1, :cond_1

    .line 47
    .line 48
    invoke-virtual {v2, p1}, Ljava/util/ArrayList;->remove(I)Ljava/lang/Object;

    .line 49
    .line 50
    .line 51
    move-result-object p1

    .line 52
    check-cast p1, Ln2;

    .line 53
    .line 54
    goto :goto_0

    .line 55
    :cond_1
    const/4 p1, 0x0

    .line 56
    :goto_0
    iget-object v2, p0, Lx0;->w:Le6;

    .line 57
    .line 58
    invoke-virtual {v2}, Le6;->e()Ljava/lang/Object;

    .line 59
    .line 60
    .line 61
    move-result-object v2

    .line 62
    sget-object v3, Lt0;->a:Ld1;

    .line 63
    .line 64
    invoke-static {v2, v3}, Lm2;->a(Ljava/lang/Object;Ljava/lang/Object;)Z

    .line 65
    .line 66
    .line 67
    move-result v3

    .line 68
    if-eqz v3, :cond_2

    .line 69
    .line 70
    new-instance v2, Lo5;

    .line 71
    .line 72
    invoke-direct {v2, v1}, Lo5;-><init>(Lb1;)V

    .line 73
    .line 74
    .line 75
    invoke-virtual {p0, v2}, Lx0;->I(Ljava/lang/Object;)V

    .line 76
    .line 77
    .line 78
    goto :goto_1

    .line 79
    :cond_2
    invoke-virtual {v2}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 80
    .line 81
    .line 82
    check-cast v2, Lo5;

    .line 83
    .line 84
    :goto_1
    if-nez p1, :cond_4

    .line 85
    .line 86
    iget p1, v2, Lo5;->a:I

    .line 87
    .line 88
    and-int/lit8 v1, p1, 0x40

    .line 89
    .line 90
    if-eqz v1, :cond_3

    .line 91
    .line 92
    and-int/lit8 p1, p1, -0x41

    .line 93
    .line 94
    iput p1, v2, Lo5;->a:I

    .line 95
    .line 96
    goto :goto_2

    .line 97
    :cond_3
    const/4 p1, 0x0

    .line 98
    goto :goto_3

    .line 99
    :cond_4
    :goto_2
    const/4 p1, 0x1

    .line 100
    :goto_3
    iget v1, v2, Lo5;->a:I

    .line 101
    .line 102
    if-eqz p1, :cond_5

    .line 103
    .line 104
    or-int/lit8 v1, v1, 0x8

    .line 105
    .line 106
    iput v1, v2, Lo5;->a:I

    .line 107
    .line 108
    goto :goto_4

    .line 109
    :cond_5
    and-int/lit8 v1, v1, -0x9

    .line 110
    .line 111
    iput v1, v2, Lo5;->a:I

    .line 112
    .line 113
    :goto_4
    iget-object p1, v0, Lm5;->a:Ljava/util/ArrayList;

    .line 114
    .line 115
    invoke-virtual {p1, v2}, Ljava/util/ArrayList;->add(Ljava/lang/Object;)Z

    .line 116
    .line 117
    .line 118
    iget p1, p0, Lx0;->r:I

    .line 119
    .line 120
    iput p1, v2, Lo5;->e:I

    .line 121
    .line 122
    iget p1, v2, Lo5;->a:I

    .line 123
    .line 124
    and-int/lit8 p1, p1, -0x11

    .line 125
    .line 126
    iput p1, v2, Lo5;->a:I

    .line 127
    .line 128
    return-object p0
.end method

.method public final E()V
    .registers 6

    .line 1
    const/4 v0, 0x0

    .line 2
    iput v0, p0, Lx0;->i:I

    .line 3
    .line 4
    iget-object v1, p0, Lx0;->b:Lf6;

    .line 5
    .line 6
    invoke-virtual {v1}, Lf6;->b()Le6;

    .line 7
    .line 8
    .line 9
    move-result-object v2

    .line 10
    iput-object v2, p0, Lx0;->w:Le6;

    .line 11
    .line 12
    const/16 v2, 0x64

    .line 13
    .line 14
    const/4 v3, 0x0

    .line 15
    invoke-virtual {p0, v2, v3, v3}, Lx0;->A(ILjava/lang/Object;Lf5;)V

    .line 16
    .line 17
    .line 18
    sget-object v2, Lz0;->a:Lf5;

    .line 19
    .line 20
    iput-object v2, p0, Lx0;->o:Lf5;

    .line 21
    .line 22
    iget-object v2, p0, Lx0;->q:Ll2;

    .line 23
    .line 24
    iget-boolean v4, p0, Lx0;->p:Z

    .line 25
    .line 26
    invoke-virtual {v2, v4}, Ll2;->c(I)V

    .line 27
    .line 28
    .line 29
    iget-object v2, p0, Lx0;->o:Lf5;

    .line 30
    .line 31
    invoke-virtual {p0, v2}, Lx0;->c(Ljava/lang/Object;)Z

    .line 32
    .line 33
    .line 34
    move-result v2

    .line 35
    iput-boolean v2, p0, Lx0;->p:Z

    .line 36
    .line 37
    iget-boolean v2, p0, Lx0;->s:Z

    .line 38
    .line 39
    if-nez v2, :cond_0

    .line 40
    .line 41
    iput-boolean v0, p0, Lx0;->s:Z

    .line 42
    .line 43
    :cond_0
    iget-object v0, p0, Lx0;->o:Lf5;

    .line 44
    .line 45
    sget-object v2, Lh2;->a:Lw6;

    .line 46
    .line 47
    invoke-virtual {v2}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 48
    .line 49
    .line 50
    invoke-virtual {v0, v2}, Lf5;->get(Ljava/lang/Object;)Ljava/lang/Object;

    .line 51
    .line 52
    .line 53
    iget-object v0, v2, Lw6;->a:Lf3;

    .line 54
    .line 55
    iget-object v0, v0, Lf3;->a:Le7;

    .line 56
    .line 57
    invoke-virtual {v0}, Le7;->a()Ljava/lang/Object;

    .line 58
    .line 59
    .line 60
    move-result-object v0

    .line 61
    check-cast v0, Ljava/util/Set;

    .line 62
    .line 63
    if-eqz v0, :cond_1

    .line 64
    .line 65
    invoke-interface {v0, v1}, Ljava/util/Set;->add(Ljava/lang/Object;)Z

    .line 66
    .line 67
    .line 68
    :cond_1
    const/16 v0, 0x3e8

    .line 69
    .line 70
    invoke-virtual {p0, v0, v3, v3}, Lx0;->A(ILjava/lang/Object;Lf5;)V

    .line 71
    .line 72
    .line 73
    return-void
.end method

.method public final F(Lo5;)Z
    .registers 7

    .line 1
    iget-object v0, p1, Lo5;->c:Le;

    .line 2
    .line 3
    if-eqz v0, :cond_1

    .line 4
    .line 5
    iget-object v1, p0, Lx0;->w:Le6;

    .line 6
    .line 7
    iget-object v1, v1, Le6;->a:Lf6;

    .line 8
    .line 9
    invoke-virtual {v1, v0}, Lf6;->a(Le;)I

    .line 10
    .line 11
    .line 12
    move-result v0

    .line 13
    iget-boolean v1, p0, Lx0;->v:Z

    .line 14
    .line 15
    if-eqz v1, :cond_1

    .line 16
    .line 17
    iget-object v1, p0, Lx0;->w:Le6;

    .line 18
    .line 19
    iget v1, v1, Le6;->g:I

    .line 20
    .line 21
    if-lt v0, v1, :cond_1

    .line 22
    .line 23
    iget-object p0, p0, Lx0;->m:Ljava/util/ArrayList;

    .line 24
    .line 25
    invoke-static {p0, v0}, Lm2;->d(Ljava/util/ArrayList;I)I

    .line 26
    .line 27
    .line 28
    move-result v1

    .line 29
    const/4 v2, 0x1

    .line 30
    const/4 v3, 0x0

    .line 31
    if-gez v1, :cond_0

    .line 32
    .line 33
    add-int/2addr v1, v2

    .line 34
    neg-int v1, v1

    .line 35
    new-instance v4, Ln2;

    .line 36
    .line 37
    invoke-direct {v4, p1, v0, v3}, Ln2;-><init>(Lo5;ILjava/lang/Object;)V

    .line 38
    .line 39
    .line 40
    invoke-virtual {p0, v1, v4}, Ljava/util/ArrayList;->add(ILjava/lang/Object;)V

    .line 41
    .line 42
    .line 43
    return v2

    .line 44
    :cond_0
    invoke-virtual {p0, v1}, Ljava/util/ArrayList;->get(I)Ljava/lang/Object;

    .line 45
    .line 46
    .line 47
    move-result-object p0

    .line 48
    check-cast p0, Ln2;

    .line 49
    .line 50
    iput-object v3, p0, Ln2;->c:Ljava/lang/Object;

    .line 51
    .line 52
    return v2

    .line 53
    :cond_1
    const/4 p0, 0x0

    .line 54
    return p0
.end method

.method public final G(II)V
    .registers 39

    .line 1
    move-object/from16 v0, p0

    .line 2
    .line 3
    move/from16 v1, p1

    .line 4
    .line 5
    move/from16 v2, p2

    .line 6
    .line 7
    invoke-virtual/range {p0 .. p1}, Lx0;->J(I)I

    .line 8
    .line 9
    .line 10
    move-result v3

    .line 11
    if-eq v3, v2, :cond_13

    .line 12
    .line 13
    if-gez v1, :cond_11

    .line 14
    .line 15
    iget-object v5, v0, Lx0;->l:Lm3;

    .line 16
    .line 17
    const/4 v6, 0x6

    .line 18
    if-nez v5, :cond_0

    .line 19
    .line 20
    new-instance v5, Lm3;

    .line 21
    .line 22
    invoke-direct {v5}, Ljava/lang/Object;-><init>()V

    .line 23
    .line 24
    .line 25
    sget-object v7, Ly5;->a:[J

    .line 26
    .line 27
    iput-object v7, v5, Lm3;->a:[J

    .line 28
    .line 29
    sget-object v7, Lk2;->a:[I

    .line 30
    .line 31
    iput-object v7, v5, Lm3;->b:[I

    .line 32
    .line 33
    iput-object v7, v5, Lm3;->c:[I

    .line 34
    .line 35
    invoke-static {v6}, Ly5;->f(I)I

    .line 36
    .line 37
    .line 38
    move-result v7

    .line 39
    invoke-virtual {v5, v7}, Lm3;->d(I)V

    .line 40
    .line 41
    .line 42
    iput-object v5, v0, Lx0;->l:Lm3;

    .line 43
    .line 44
    :cond_0
    invoke-static {v1}, Ljava/lang/Integer;->hashCode(I)I

    .line 45
    .line 46
    .line 47
    move-result v0

    .line 48
    const v7, -0x3361d2af    # -8.293031E7f

    .line 49
    .line 50
    .line 51
    mul-int/2addr v0, v7

    .line 52
    shl-int/lit8 v8, v0, 0x10

    .line 53
    .line 54
    xor-int/2addr v0, v8

    .line 55
    ushr-int/lit8 v8, v0, 0x7

    .line 56
    .line 57
    and-int/lit8 v9, v0, 0x7f

    .line 58
    .line 59
    iget v10, v5, Lm3;->d:I

    .line 60
    .line 61
    and-int v0, v8, v10

    .line 62
    .line 63
    const/4 v11, 0x0

    .line 64
    :goto_0
    iget-object v12, v5, Lm3;->a:[J

    .line 65
    .line 66
    shr-int/lit8 v13, v0, 0x3

    .line 67
    .line 68
    and-int/lit8 v14, v0, 0x7

    .line 69
    .line 70
    shl-int/lit8 v14, v14, 0x3

    .line 71
    .line 72
    aget-wide v15, v12, v13

    .line 73
    .line 74
    ushr-long/2addr v15, v14

    .line 75
    const/16 v17, 0x1

    .line 76
    .line 77
    add-int/lit8 v13, v13, 0x1

    .line 78
    .line 79
    aget-wide v18, v12, v13

    .line 80
    .line 81
    rsub-int/lit8 v12, v14, 0x40

    .line 82
    .line 83
    shl-long v18, v18, v12

    .line 84
    .line 85
    int-to-long v12, v14

    .line 86
    neg-long v12, v12

    .line 87
    const/16 v14, 0x3f

    .line 88
    .line 89
    shr-long/2addr v12, v14

    .line 90
    and-long v18, v18, v12

    .line 91
    .line 92
    or-long v12, v15, v18

    .line 93
    .line 94
    int-to-long v14, v9

    .line 95
    const-wide v18, 0x101010101010101L

    .line 96
    .line 97
    .line 98
    .line 99
    .line 100
    mul-long v20, v14, v18

    .line 101
    .line 102
    move/from16 v16, v6

    .line 103
    .line 104
    move/from16 v22, v7

    .line 105
    .line 106
    xor-long v6, v12, v20

    .line 107
    .line 108
    sub-long v18, v6, v18

    .line 109
    .line 110
    not-long v6, v6

    .line 111
    and-long v18, v18, v6

    .line 112
    .line 113
    const-wide v6, -0x7f7f7f7f7f7f7f80L    # -2.937446524422997E-306

    .line 114
    .line 115
    .line 116
    .line 117
    .line 118
    and-long v18, v18, v6

    .line 119
    .line 120
    :goto_1
    const-wide/16 v20, 0x0

    .line 121
    .line 122
    cmp-long v23, v18, v20

    .line 123
    .line 124
    if-eqz v23, :cond_2

    .line 125
    .line 126
    invoke-static/range {v18 .. v19}, Ljava/lang/Long;->numberOfTrailingZeros(J)I

    .line 127
    .line 128
    .line 129
    move-result v20

    .line 130
    shr-int/lit8 v20, v20, 0x3

    .line 131
    .line 132
    add-int v20, v0, v20

    .line 133
    .line 134
    and-int v20, v20, v10

    .line 135
    .line 136
    move-wide/from16 v23, v6

    .line 137
    .line 138
    iget-object v6, v5, Lm3;->b:[I

    .line 139
    .line 140
    aget v6, v6, v20

    .line 141
    .line 142
    if-ne v6, v1, :cond_1

    .line 143
    .line 144
    move/from16 v0, v20

    .line 145
    .line 146
    goto/16 :goto_b

    .line 147
    .line 148
    :cond_1
    const-wide/16 v6, 0x1

    .line 149
    .line 150
    sub-long v6, v18, v6

    .line 151
    .line 152
    and-long v18, v18, v6

    .line 153
    .line 154
    move-wide/from16 v6, v23

    .line 155
    .line 156
    goto :goto_1

    .line 157
    :cond_2
    move-wide/from16 v23, v6

    .line 158
    .line 159
    not-long v6, v12

    .line 160
    shl-long v6, v6, v16

    .line 161
    .line 162
    and-long/2addr v12, v6

    .line 163
    and-long v12, v12, v23

    .line 164
    .line 165
    cmp-long v6, v12, v20

    .line 166
    .line 167
    const/16 v7, 0x8

    .line 168
    .line 169
    if-eqz v6, :cond_10

    .line 170
    .line 171
    invoke-virtual {v5, v8}, Lm3;->a(I)I

    .line 172
    .line 173
    .line 174
    move-result v0

    .line 175
    iget v6, v5, Lm3;->f:I

    .line 176
    .line 177
    const-wide/16 v11, 0xff

    .line 178
    .line 179
    if-nez v6, :cond_d

    .line 180
    .line 181
    iget-object v6, v5, Lm3;->a:[J

    .line 182
    .line 183
    shr-int/lit8 v13, v0, 0x3

    .line 184
    .line 185
    aget-wide v18, v6, v13

    .line 186
    .line 187
    and-int/lit8 v6, v0, 0x7

    .line 188
    .line 189
    shl-int/lit8 v6, v6, 0x3

    .line 190
    .line 191
    shr-long v18, v18, v6

    .line 192
    .line 193
    and-long v18, v18, v11

    .line 194
    .line 195
    const-wide/16 v20, 0xfe

    .line 196
    .line 197
    cmp-long v6, v18, v20

    .line 198
    .line 199
    if-eqz v6, :cond_d

    .line 200
    .line 201
    iget v0, v5, Lm3;->d:I

    .line 202
    .line 203
    if-le v0, v7, :cond_b

    .line 204
    .line 205
    iget v6, v5, Lm3;->e:I

    .line 206
    .line 207
    const-wide/16 v18, 0x80

    .line 208
    .line 209
    int-to-long v9, v6

    .line 210
    const/4 v6, 0x5

    .line 211
    shl-long/2addr v9, v6

    .line 212
    move-wide/from16 v23, v11

    .line 213
    .line 214
    int-to-long v11, v0

    .line 215
    const-wide/16 v25, 0x19

    .line 216
    .line 217
    mul-long v11, v11, v25

    .line 218
    .line 219
    invoke-static {v9, v10, v11, v12}, Ljava/lang/Long;->compareUnsigned(JJ)I

    .line 220
    .line 221
    .line 222
    move-result v0

    .line 223
    if-gtz v0, :cond_a

    .line 224
    .line 225
    iget-object v0, v5, Lm3;->a:[J

    .line 226
    .line 227
    iget v6, v5, Lm3;->d:I

    .line 228
    .line 229
    iget-object v9, v5, Lm3;->b:[I

    .line 230
    .line 231
    iget-object v10, v5, Lm3;->c:[I

    .line 232
    .line 233
    invoke-static {v0, v6}, Ly5;->a([JI)V

    .line 234
    .line 235
    .line 236
    const/4 v11, 0x0

    .line 237
    const/4 v12, -0x1

    .line 238
    :goto_2
    if-eq v11, v6, :cond_8

    .line 239
    .line 240
    shr-int/lit8 v13, v11, 0x3

    .line 241
    .line 242
    aget-wide v25, v0, v13

    .line 243
    .line 244
    and-int/lit8 v16, v11, 0x7

    .line 245
    .line 246
    shl-int/lit8 v16, v16, 0x3

    .line 247
    .line 248
    shr-long v25, v25, v16

    .line 249
    .line 250
    and-long v25, v25, v23

    .line 251
    .line 252
    cmp-long v27, v25, v18

    .line 253
    .line 254
    if-nez v27, :cond_3

    .line 255
    .line 256
    add-int/lit8 v12, v11, 0x1

    .line 257
    .line 258
    move/from16 v35, v12

    .line 259
    .line 260
    move v12, v11

    .line 261
    move/from16 v11, v35

    .line 262
    .line 263
    goto :goto_2

    .line 264
    :cond_3
    cmp-long v25, v25, v20

    .line 265
    .line 266
    if-eqz v25, :cond_4

    .line 267
    .line 268
    add-int/lit8 v11, v11, 0x1

    .line 269
    .line 270
    goto :goto_2

    .line 271
    :cond_4
    aget v25, v9, v11

    .line 272
    .line 273
    invoke-static/range {v25 .. v25}, Ljava/lang/Integer;->hashCode(I)I

    .line 274
    .line 275
    .line 276
    move-result v25

    .line 277
    mul-int v25, v25, v22

    .line 278
    .line 279
    shl-int/lit8 v26, v25, 0x10

    .line 280
    .line 281
    xor-int v25, v25, v26

    .line 282
    .line 283
    move/from16 p0, v7

    .line 284
    .line 285
    ushr-int/lit8 v7, v25, 0x7

    .line 286
    .line 287
    invoke-virtual {v5, v7}, Lm3;->a(I)I

    .line 288
    .line 289
    .line 290
    move-result v26

    .line 291
    and-int/2addr v7, v6

    .line 292
    sub-int v27, v26, v7

    .line 293
    .line 294
    and-int v27, v27, v6

    .line 295
    .line 296
    const/16 v28, 0x0

    .line 297
    .line 298
    div-int/lit8 v4, v27, 0x8

    .line 299
    .line 300
    sub-int v7, v11, v7

    .line 301
    .line 302
    and-int/2addr v7, v6

    .line 303
    div-int/lit8 v7, v7, 0x8

    .line 304
    .line 305
    const-wide v29, 0xffffffffffffffL

    .line 306
    .line 307
    .line 308
    .line 309
    .line 310
    const-wide/high16 v31, -0x8000000000000000L

    .line 311
    .line 312
    if-ne v4, v7, :cond_5

    .line 313
    .line 314
    and-int/lit8 v4, v25, 0x7f

    .line 315
    .line 316
    int-to-long v3, v4

    .line 317
    aget-wide v25, v0, v13

    .line 318
    .line 319
    move/from16 v27, v8

    .line 320
    .line 321
    shl-long v7, v23, v16

    .line 322
    .line 323
    not-long v7, v7

    .line 324
    and-long v25, v25, v7

    .line 325
    .line 326
    shl-long v3, v3, v16

    .line 327
    .line 328
    or-long v25, v25, v3

    .line 329
    .line 330
    aput-wide v25, v0, v13

    .line 331
    .line 332
    array-length v3, v0

    .line 333
    add-int/lit8 v3, v3, -0x1

    .line 334
    .line 335
    aget-wide v7, v0, v28

    .line 336
    .line 337
    and-long v7, v7, v29

    .line 338
    .line 339
    or-long v7, v7, v31

    .line 340
    .line 341
    aput-wide v7, v0, v3

    .line 342
    .line 343
    :goto_3
    add-int/lit8 v11, v11, 0x1

    .line 344
    .line 345
    move/from16 v7, p0

    .line 346
    .line 347
    move/from16 v8, v27

    .line 348
    .line 349
    goto :goto_2

    .line 350
    :cond_5
    move/from16 v27, v8

    .line 351
    .line 352
    shr-int/lit8 v3, v26, 0x3

    .line 353
    .line 354
    aget-wide v7, v0, v3

    .line 355
    .line 356
    and-int/lit8 v4, v26, 0x7

    .line 357
    .line 358
    shl-int/lit8 v4, v4, 0x3

    .line 359
    .line 360
    shr-long v33, v7, v4

    .line 361
    .line 362
    and-long v33, v33, v23

    .line 363
    .line 364
    cmp-long v33, v33, v18

    .line 365
    .line 366
    if-nez v33, :cond_6

    .line 367
    .line 368
    and-int/lit8 v12, v25, 0x7f

    .line 369
    .line 370
    int-to-long v1, v12

    .line 371
    move-wide/from16 v33, v1

    .line 372
    .line 373
    shl-long v1, v23, v4

    .line 374
    .line 375
    not-long v1, v1

    .line 376
    and-long/2addr v7, v1

    .line 377
    shl-long v1, v33, v4

    .line 378
    .line 379
    or-long/2addr v7, v1

    .line 380
    aput-wide v7, v0, v3

    .line 381
    .line 382
    aget-wide v1, v0, v13

    .line 383
    .line 384
    shl-long v3, v23, v16

    .line 385
    .line 386
    not-long v3, v3

    .line 387
    and-long/2addr v1, v3

    .line 388
    shl-long v3, v18, v16

    .line 389
    .line 390
    or-long/2addr v1, v3

    .line 391
    aput-wide v1, v0, v13

    .line 392
    .line 393
    aget v1, v9, v11

    .line 394
    .line 395
    aput v1, v9, v26

    .line 396
    .line 397
    aput v28, v9, v11

    .line 398
    .line 399
    aget v1, v10, v11

    .line 400
    .line 401
    aput v1, v10, v26

    .line 402
    .line 403
    aput v28, v10, v11

    .line 404
    .line 405
    move v12, v11

    .line 406
    goto :goto_4

    .line 407
    :cond_6
    and-int/lit8 v1, v25, 0x7f

    .line 408
    .line 409
    int-to-long v1, v1

    .line 410
    move-wide/from16 v33, v1

    .line 411
    .line 412
    shl-long v1, v23, v4

    .line 413
    .line 414
    not-long v1, v1

    .line 415
    and-long/2addr v7, v1

    .line 416
    shl-long v1, v33, v4

    .line 417
    .line 418
    or-long/2addr v7, v1

    .line 419
    aput-wide v7, v0, v3

    .line 420
    .line 421
    const/4 v7, -0x1

    .line 422
    if-ne v12, v7, :cond_7

    .line 423
    .line 424
    add-int/lit8 v1, v11, 0x1

    .line 425
    .line 426
    invoke-static {v0, v1, v6}, Ly5;->b([JII)I

    .line 427
    .line 428
    .line 429
    move-result v12

    .line 430
    :cond_7
    aget v1, v9, v26

    .line 431
    .line 432
    aput v1, v9, v12

    .line 433
    .line 434
    aget v1, v9, v11

    .line 435
    .line 436
    aput v1, v9, v26

    .line 437
    .line 438
    aget v1, v9, v12

    .line 439
    .line 440
    aput v1, v9, v11

    .line 441
    .line 442
    aget v1, v10, v26

    .line 443
    .line 444
    aput v1, v10, v12

    .line 445
    .line 446
    aget v1, v10, v11

    .line 447
    .line 448
    aput v1, v10, v26

    .line 449
    .line 450
    aget v1, v10, v12

    .line 451
    .line 452
    aput v1, v10, v11

    .line 453
    .line 454
    add-int/lit8 v11, v11, -0x1

    .line 455
    .line 456
    :goto_4
    array-length v1, v0

    .line 457
    add-int/lit8 v1, v1, -0x1

    .line 458
    .line 459
    aget-wide v2, v0, v28

    .line 460
    .line 461
    and-long v2, v2, v29

    .line 462
    .line 463
    or-long v2, v2, v31

    .line 464
    .line 465
    aput-wide v2, v0, v1

    .line 466
    .line 467
    goto :goto_3

    .line 468
    :cond_8
    move/from16 v27, v8

    .line 469
    .line 470
    const/16 v28, 0x0

    .line 471
    .line 472
    iget v0, v5, Lm3;->d:I

    .line 473
    .line 474
    invoke-static {v0}, Ly5;->c(I)I

    .line 475
    .line 476
    .line 477
    move-result v0

    .line 478
    iget v1, v5, Lm3;->e:I

    .line 479
    .line 480
    sub-int/2addr v0, v1

    .line 481
    iput v0, v5, Lm3;->f:I

    .line 482
    .line 483
    :cond_9
    move/from16 v1, v27

    .line 484
    .line 485
    goto/16 :goto_9

    .line 486
    .line 487
    :cond_a
    :goto_5
    move/from16 v27, v8

    .line 488
    .line 489
    const/16 v28, 0x0

    .line 490
    .line 491
    goto :goto_6

    .line 492
    :cond_b
    move-wide/from16 v23, v11

    .line 493
    .line 494
    const-wide/16 v18, 0x80

    .line 495
    .line 496
    goto :goto_5

    .line 497
    :goto_6
    iget v0, v5, Lm3;->d:I

    .line 498
    .line 499
    invoke-static {v0}, Ly5;->d(I)I

    .line 500
    .line 501
    .line 502
    move-result v0

    .line 503
    iget-object v1, v5, Lm3;->a:[J

    .line 504
    .line 505
    iget-object v2, v5, Lm3;->b:[I

    .line 506
    .line 507
    iget-object v3, v5, Lm3;->c:[I

    .line 508
    .line 509
    iget v4, v5, Lm3;->d:I

    .line 510
    .line 511
    invoke-virtual {v5, v0}, Lm3;->d(I)V

    .line 512
    .line 513
    .line 514
    iget-object v0, v5, Lm3;->a:[J

    .line 515
    .line 516
    iget-object v6, v5, Lm3;->b:[I

    .line 517
    .line 518
    iget-object v7, v5, Lm3;->c:[I

    .line 519
    .line 520
    iget v8, v5, Lm3;->d:I

    .line 521
    .line 522
    move/from16 v9, v28

    .line 523
    .line 524
    :goto_7
    if-ge v9, v4, :cond_9

    .line 525
    .line 526
    shr-int/lit8 v10, v9, 0x3

    .line 527
    .line 528
    aget-wide v10, v1, v10

    .line 529
    .line 530
    and-int/lit8 v12, v9, 0x7

    .line 531
    .line 532
    shl-int/lit8 v12, v12, 0x3

    .line 533
    .line 534
    shr-long/2addr v10, v12

    .line 535
    and-long v10, v10, v23

    .line 536
    .line 537
    cmp-long v10, v10, v18

    .line 538
    .line 539
    if-gez v10, :cond_c

    .line 540
    .line 541
    aget v10, v2, v9

    .line 542
    .line 543
    invoke-static {v10}, Ljava/lang/Integer;->hashCode(I)I

    .line 544
    .line 545
    .line 546
    move-result v11

    .line 547
    mul-int v11, v11, v22

    .line 548
    .line 549
    shl-int/lit8 v12, v11, 0x10

    .line 550
    .line 551
    xor-int/2addr v11, v12

    .line 552
    ushr-int/lit8 v12, v11, 0x7

    .line 553
    .line 554
    invoke-virtual {v5, v12}, Lm3;->a(I)I

    .line 555
    .line 556
    .line 557
    move-result v12

    .line 558
    and-int/lit8 v11, v11, 0x7f

    .line 559
    .line 560
    move-object/from16 v16, v0

    .line 561
    .line 562
    move-object v13, v1

    .line 563
    int-to-long v0, v11

    .line 564
    shr-int/lit8 v11, v12, 0x3

    .line 565
    .line 566
    and-int/lit8 v20, v12, 0x7

    .line 567
    .line 568
    shl-int/lit8 v20, v20, 0x3

    .line 569
    .line 570
    aget-wide v25, v16, v11

    .line 571
    .line 572
    move-wide/from16 v29, v0

    .line 573
    .line 574
    shl-long v0, v23, v20

    .line 575
    .line 576
    not-long v0, v0

    .line 577
    and-long v25, v25, v0

    .line 578
    .line 579
    shl-long v0, v29, v20

    .line 580
    .line 581
    or-long v25, v25, v0

    .line 582
    .line 583
    aput-wide v25, v16, v11

    .line 584
    .line 585
    add-int/lit8 v0, v12, -0x7

    .line 586
    .line 587
    and-int/2addr v0, v8

    .line 588
    and-int/lit8 v1, v8, 0x7

    .line 589
    .line 590
    add-int/2addr v0, v1

    .line 591
    shr-int/lit8 v0, v0, 0x3

    .line 592
    .line 593
    aput-wide v25, v16, v0

    .line 594
    .line 595
    aput v10, v6, v12

    .line 596
    .line 597
    aget v0, v3, v9

    .line 598
    .line 599
    aput v0, v7, v12

    .line 600
    .line 601
    goto :goto_8

    .line 602
    :cond_c
    move-object/from16 v16, v0

    .line 603
    .line 604
    move-object v13, v1

    .line 605
    :goto_8
    add-int/lit8 v9, v9, 0x1

    .line 606
    .line 607
    move-object v1, v13

    .line 608
    move-object/from16 v0, v16

    .line 609
    .line 610
    goto :goto_7

    .line 611
    :goto_9
    invoke-virtual {v5, v1}, Lm3;->a(I)I

    .line 612
    .line 613
    .line 614
    move-result v0

    .line 615
    goto :goto_a

    .line 616
    :cond_d
    move-wide/from16 v23, v11

    .line 617
    .line 618
    const-wide/16 v18, 0x80

    .line 619
    .line 620
    const/16 v28, 0x0

    .line 621
    .line 622
    :goto_a
    iget v1, v5, Lm3;->e:I

    .line 623
    .line 624
    add-int/lit8 v1, v1, 0x1

    .line 625
    .line 626
    iput v1, v5, Lm3;->e:I

    .line 627
    .line 628
    iget v1, v5, Lm3;->f:I

    .line 629
    .line 630
    iget-object v2, v5, Lm3;->a:[J

    .line 631
    .line 632
    shr-int/lit8 v3, v0, 0x3

    .line 633
    .line 634
    aget-wide v6, v2, v3

    .line 635
    .line 636
    and-int/lit8 v4, v0, 0x7

    .line 637
    .line 638
    shl-int/lit8 v4, v4, 0x3

    .line 639
    .line 640
    shr-long v8, v6, v4

    .line 641
    .line 642
    and-long v8, v8, v23

    .line 643
    .line 644
    cmp-long v8, v8, v18

    .line 645
    .line 646
    if-eqz v8, :cond_e

    .line 647
    .line 648
    move/from16 v17, v28

    .line 649
    .line 650
    :cond_e
    sub-int v1, v1, v17

    .line 651
    .line 652
    iput v1, v5, Lm3;->f:I

    .line 653
    .line 654
    iget v1, v5, Lm3;->d:I

    .line 655
    .line 656
    shl-long v11, v23, v4

    .line 657
    .line 658
    not-long v8, v11

    .line 659
    and-long/2addr v6, v8

    .line 660
    shl-long/2addr v14, v4

    .line 661
    or-long/2addr v6, v14

    .line 662
    aput-wide v6, v2, v3

    .line 663
    .line 664
    add-int/lit8 v3, v0, -0x7

    .line 665
    .line 666
    and-int/2addr v3, v1

    .line 667
    and-int/lit8 v1, v1, 0x7

    .line 668
    .line 669
    add-int/2addr v3, v1

    .line 670
    shr-int/lit8 v3, v3, 0x3

    .line 671
    .line 672
    aput-wide v6, v2, v3

    .line 673
    .line 674
    not-int v0, v0

    .line 675
    :goto_b
    if-gez v0, :cond_f

    .line 676
    .line 677
    not-int v0, v0

    .line 678
    :cond_f
    iget-object v1, v5, Lm3;->b:[I

    .line 679
    .line 680
    aput p1, v1, v0

    .line 681
    .line 682
    iget-object v1, v5, Lm3;->c:[I

    .line 683
    .line 684
    aput p2, v1, v0

    .line 685
    .line 686
    return-void

    .line 687
    :cond_10
    move/from16 p0, v7

    .line 688
    .line 689
    add-int/lit8 v11, v11, 0x8

    .line 690
    .line 691
    add-int/2addr v0, v11

    .line 692
    and-int/2addr v0, v10

    .line 693
    move/from16 v6, v16

    .line 694
    .line 695
    move/from16 v7, v22

    .line 696
    .line 697
    move/from16 v1, p1

    .line 698
    .line 699
    goto/16 :goto_0

    .line 700
    .line 701
    :cond_11
    const/16 v28, 0x0

    .line 702
    .line 703
    iget-object v1, v0, Lx0;->k:[I

    .line 704
    .line 705
    if-nez v1, :cond_12

    .line 706
    .line 707
    iget-object v1, v0, Lx0;->w:Le6;

    .line 708
    .line 709
    iget v1, v1, Le6;->c:I

    .line 710
    .line 711
    new-array v2, v1, [I

    .line 712
    .line 713
    move/from16 v3, v28

    .line 714
    .line 715
    const/4 v7, -0x1

    .line 716
    invoke-static {v2, v3, v1, v7}, Ljava/util/Arrays;->fill([IIII)V

    .line 717
    .line 718
    .line 719
    iput-object v2, v0, Lx0;->k:[I

    .line 720
    .line 721
    move-object v1, v2

    .line 722
    :cond_12
    aput p2, v1, p1

    .line 723
    .line 724
    :cond_13
    return-void
.end method

.method public final H(II)V
    .registers 9

    .line 1
    invoke-virtual {p0, p1}, Lx0;->J(I)I

    .line 2
    .line 3
    .line 4
    move-result v0

    .line 5
    if-eq v0, p2, :cond_3

    .line 6
    .line 7
    sub-int/2addr p2, v0

    .line 8
    iget-object v0, p0, Lx0;->e:Lm5;

    .line 9
    .line 10
    iget-object v1, v0, Lm5;->a:Ljava/util/ArrayList;

    .line 11
    .line 12
    invoke-virtual {v1}, Ljava/util/ArrayList;->size()I

    .line 13
    .line 14
    .line 15
    move-result v1

    .line 16
    add-int/lit8 v1, v1, -0x1

    .line 17
    .line 18
    :goto_0
    const/4 v2, -0x1

    .line 19
    if-eq p1, v2, :cond_3

    .line 20
    .line 21
    invoke-virtual {p0, p1}, Lx0;->J(I)I

    .line 22
    .line 23
    .line 24
    move-result v3

    .line 25
    add-int/2addr v3, p2

    .line 26
    invoke-virtual {p0, p1, v3}, Lx0;->G(II)V

    .line 27
    .line 28
    .line 29
    move v4, v1

    .line 30
    :goto_1
    if-ge v2, v4, :cond_1

    .line 31
    .line 32
    iget-object v5, v0, Lm5;->a:Ljava/util/ArrayList;

    .line 33
    .line 34
    invoke-virtual {v5, v4}, Ljava/util/ArrayList;->get(I)Ljava/lang/Object;

    .line 35
    .line 36
    .line 37
    move-result-object v5

    .line 38
    check-cast v5, Le5;

    .line 39
    .line 40
    if-eqz v5, :cond_0

    .line 41
    .line 42
    invoke-virtual {v5, p1, v3}, Le5;->a(II)Z

    .line 43
    .line 44
    .line 45
    move-result v5

    .line 46
    if-eqz v5, :cond_0

    .line 47
    .line 48
    add-int/lit8 v4, v4, -0x1

    .line 49
    .line 50
    move v1, v4

    .line 51
    goto :goto_2

    .line 52
    :cond_0
    add-int/lit8 v4, v4, -0x1

    .line 53
    .line 54
    goto :goto_1

    .line 55
    :cond_1
    :goto_2
    iget-object v2, p0, Lx0;->w:Le6;

    .line 56
    .line 57
    if-gez p1, :cond_2

    .line 58
    .line 59
    iget p1, v2, Le6;->i:I

    .line 60
    .line 61
    goto :goto_0

    .line 62
    :cond_2
    iget-object v2, v2, Le6;->b:[I

    .line 63
    .line 64
    invoke-static {v2, p1}, Lf;->i([II)Z

    .line 65
    .line 66
    .line 67
    move-result v2

    .line 68
    if-nez v2, :cond_3

    .line 69
    .line 70
    iget-object v2, p0, Lx0;->w:Le6;

    .line 71
    .line 72
    iget-object v2, v2, Le6;->b:[I

    .line 73
    .line 74
    mul-int/lit8 p1, p1, 0x5

    .line 75
    .line 76
    add-int/lit8 p1, p1, 0x2

    .line 77
    .line 78
    aget p1, v2, p1

    .line 79
    .line 80
    goto :goto_0

    .line 81
    :cond_3
    return-void
.end method

.method public final I(Ljava/lang/Object;)V
    .registers 21

    .line 1
    move-object/from16 v0, p0

    .line 2
    .line 3
    move-object/from16 v1, p1

    .line 4
    .line 5
    const/4 v2, 0x1

    .line 6
    invoke-static {v2}, Lz4;->e(I)I

    .line 7
    .line 8
    .line 9
    move-result v3

    .line 10
    iget-boolean v4, v0, Lx0;->C:Z

    .line 11
    .line 12
    const/4 v5, 0x2

    .line 13
    if-eqz v4, :cond_4

    .line 14
    .line 15
    iget-object v0, v0, Lx0;->y:Lh6;

    .line 16
    .line 17
    iget v3, v0, Lh6;->n:I

    .line 18
    .line 19
    if-lez v3, :cond_3

    .line 20
    .line 21
    iget v3, v0, Lh6;->i:I

    .line 22
    .line 23
    iget v4, v0, Lh6;->k:I

    .line 24
    .line 25
    if-eq v3, v4, :cond_3

    .line 26
    .line 27
    iget-object v3, v0, Lh6;->s:Lo3;

    .line 28
    .line 29
    if-nez v3, :cond_0

    .line 30
    .line 31
    new-instance v3, Lo3;

    .line 32
    .line 33
    invoke-direct {v3}, Lo3;-><init>()V

    .line 34
    .line 35
    .line 36
    :cond_0
    iput-object v3, v0, Lh6;->s:Lo3;

    .line 37
    .line 38
    iget v0, v0, Lh6;->v:I

    .line 39
    .line 40
    invoke-virtual {v3, v0}, Lo3;->b(I)Ljava/lang/Object;

    .line 41
    .line 42
    .line 43
    move-result-object v4

    .line 44
    if-nez v4, :cond_1

    .line 45
    .line 46
    new-instance v4, Lr3;

    .line 47
    .line 48
    invoke-direct {v4}, Ljava/lang/Object;-><init>()V

    .line 49
    .line 50
    .line 51
    const/16 v6, 0x10

    .line 52
    .line 53
    new-array v6, v6, [Ljava/lang/Object;

    .line 54
    .line 55
    iput-object v6, v4, Lr3;->a:[Ljava/lang/Object;

    .line 56
    .line 57
    invoke-virtual {v3, v0, v4}, Lo3;->d(ILjava/lang/Object;)V

    .line 58
    .line 59
    .line 60
    :cond_1
    check-cast v4, Lr3;

    .line 61
    .line 62
    iget v0, v4, Lr3;->b:I

    .line 63
    .line 64
    add-int/2addr v0, v2

    .line 65
    iget-object v3, v4, Lr3;->a:[Ljava/lang/Object;

    .line 66
    .line 67
    array-length v6, v3

    .line 68
    if-ge v6, v0, :cond_2

    .line 69
    .line 70
    array-length v6, v3

    .line 71
    mul-int/lit8 v6, v6, 0x3

    .line 72
    .line 73
    div-int/2addr v6, v5

    .line 74
    invoke-static {v0, v6}, Ljava/lang/Math;->max(II)I

    .line 75
    .line 76
    .line 77
    move-result v0

    .line 78
    invoke-static {v3, v0}, Ljava/util/Arrays;->copyOf([Ljava/lang/Object;I)[Ljava/lang/Object;

    .line 79
    .line 80
    .line 81
    move-result-object v3

    .line 82
    iput-object v3, v4, Lr3;->a:[Ljava/lang/Object;

    .line 83
    .line 84
    :cond_2
    iget v0, v4, Lr3;->b:I

    .line 85
    .line 86
    aput-object v1, v3, v0

    .line 87
    .line 88
    add-int/2addr v0, v2

    .line 89
    iput v0, v4, Lr3;->b:I

    .line 90
    .line 91
    return-void

    .line 92
    :cond_3
    invoke-virtual {v0, v1}, Lh6;->y(Ljava/lang/Object;)Ljava/lang/Object;

    .line 93
    .line 94
    .line 95
    return-void

    .line 96
    :cond_4
    iget-object v4, v0, Lx0;->w:Le6;

    .line 97
    .line 98
    iget-boolean v6, v4, Le6;->n:Z

    .line 99
    .line 100
    iget-object v8, v0, Lx0;->z:Lv0;

    .line 101
    .line 102
    const-string v9, ")."

    .line 103
    .line 104
    const-string v10, " object arguments ("

    .line 105
    .line 106
    const-string v11, ") and "

    .line 107
    .line 108
    const-string v12, " int arguments ("

    .line 109
    .line 110
    const-string v13, ". Not all arguments were provided. Missing "

    .line 111
    .line 112
    const-string v14, "Error while pushing "

    .line 113
    .line 114
    const/4 v15, 0x0

    .line 115
    const/16 v16, 0x0

    .line 116
    .line 117
    const-string v7, ", "

    .line 118
    .line 119
    if-eqz v6, :cond_f

    .line 120
    .line 121
    iget v6, v4, Le6;->l:I

    .line 122
    .line 123
    move/from16 v17, v5

    .line 124
    .line 125
    iget-object v5, v4, Le6;->b:[I

    .line 126
    .line 127
    iget v4, v4, Le6;->i:I

    .line 128
    .line 129
    invoke-static {v5, v4}, Lf;->n([II)I

    .line 130
    .line 131
    .line 132
    move-result v4

    .line 133
    sub-int/2addr v6, v4

    .line 134
    sub-int/2addr v6, v2

    .line 135
    iget-object v4, v8, Lv0;->a:Lx0;

    .line 136
    .line 137
    iget-object v4, v4, Lx0;->w:Le6;

    .line 138
    .line 139
    iget v4, v4, Le6;->i:I

    .line 140
    .line 141
    iget v5, v8, Lv0;->f:I

    .line 142
    .line 143
    sub-int/2addr v4, v5

    .line 144
    if-gez v4, :cond_a

    .line 145
    .line 146
    iget-object v0, v0, Lx0;->w:Le6;

    .line 147
    .line 148
    iget v4, v0, Le6;->i:I

    .line 149
    .line 150
    invoke-virtual {v0, v4}, Le6;->a(I)Le;

    .line 151
    .line 152
    .line 153
    move-result-object v0

    .line 154
    iget-object v4, v8, Lv0;->b:Ln;

    .line 155
    .line 156
    iget-object v4, v4, Ln;->c:Lz4;

    .line 157
    .line 158
    sget-object v5, Lu4;->d:Lu4;

    .line 159
    .line 160
    invoke-virtual {v4, v5}, Lz4;->j(Lx4;)V

    .line 161
    .line 162
    .line 163
    invoke-static {v4, v15, v1}, Lk7;->g(Lz4;ILjava/lang/Object;)V

    .line 164
    .line 165
    .line 166
    invoke-static {v4, v2, v0}, Lk7;->g(Lz4;ILjava/lang/Object;)V

    .line 167
    .line 168
    .line 169
    invoke-static {v4, v15, v6}, Lk7;->f(Lz4;II)V

    .line 170
    .line 171
    .line 172
    iget v0, v4, Lz4;->i:I

    .line 173
    .line 174
    if-ne v0, v3, :cond_5

    .line 175
    .line 176
    iget v0, v4, Lz4;->j:I

    .line 177
    .line 178
    invoke-static/range {v17 .. v17}, Lz4;->e(I)I

    .line 179
    .line 180
    .line 181
    move-result v1

    .line 182
    if-eq v0, v1, :cond_10

    .line 183
    .line 184
    :cond_5
    new-instance v0, Ljava/lang/StringBuilder;

    .line 185
    .line 186
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V

    .line 187
    .line 188
    .line 189
    iget v1, v4, Lz4;->i:I

    .line 190
    .line 191
    and-int/2addr v1, v2

    .line 192
    if-eqz v1, :cond_6

    .line 193
    .line 194
    invoke-virtual {v5, v15}, Lu4;->b(I)Ljava/lang/String;

    .line 195
    .line 196
    .line 197
    move-result-object v1

    .line 198
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 199
    .line 200
    .line 201
    move v1, v2

    .line 202
    goto :goto_0

    .line 203
    :cond_6
    move v1, v15

    .line 204
    :goto_0
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 205
    .line 206
    .line 207
    move-result-object v0

    .line 208
    new-instance v3, Ljava/lang/StringBuilder;

    .line 209
    .line 210
    invoke-direct {v3}, Ljava/lang/StringBuilder;-><init>()V

    .line 211
    .line 212
    .line 213
    move v6, v15

    .line 214
    move/from16 v8, v17

    .line 215
    .line 216
    :goto_1
    if-ge v15, v8, :cond_9

    .line 217
    .line 218
    shl-int v17, v2, v15

    .line 219
    .line 220
    iget v8, v4, Lz4;->j:I

    .line 221
    .line 222
    and-int v17, v17, v8

    .line 223
    .line 224
    if-eqz v17, :cond_8

    .line 225
    .line 226
    if-lez v1, :cond_7

    .line 227
    .line 228
    invoke-virtual {v3, v7}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 229
    .line 230
    .line 231
    :cond_7
    invoke-virtual {v5, v15}, Lu4;->c(I)Ljava/lang/String;

    .line 232
    .line 233
    .line 234
    move-result-object v8

    .line 235
    invoke-virtual {v3, v8}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 236
    .line 237
    .line 238
    add-int/lit8 v6, v6, 0x1

    .line 239
    .line 240
    :cond_8
    add-int/lit8 v15, v15, 0x1

    .line 241
    .line 242
    const/4 v8, 0x2

    .line 243
    goto :goto_1

    .line 244
    :cond_9
    invoke-virtual {v3}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 245
    .line 246
    .line 247
    move-result-object v2

    .line 248
    new-instance v3, Ljava/lang/StringBuilder;

    .line 249
    .line 250
    invoke-direct {v3, v14}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 251
    .line 252
    .line 253
    invoke-virtual {v3, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 254
    .line 255
    .line 256
    invoke-virtual {v3, v13}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 257
    .line 258
    .line 259
    invoke-virtual {v3, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 260
    .line 261
    .line 262
    invoke-virtual {v3, v12}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 263
    .line 264
    .line 265
    invoke-static {v3, v0, v11, v6, v10}, Lw0;->c(Ljava/lang/StringBuilder;Ljava/lang/String;Ljava/lang/String;ILjava/lang/String;)V

    .line 266
    .line 267
    .line 268
    invoke-static {v3, v2, v9}, Lw0;->b(Ljava/lang/StringBuilder;Ljava/lang/String;Ljava/lang/String;)V

    .line 269
    .line 270
    .line 271
    throw v16

    .line 272
    :cond_a
    invoke-virtual {v8, v2}, Lv0;->d(Z)V

    .line 273
    .line 274
    .line 275
    iget-object v0, v8, Lv0;->b:Ln;

    .line 276
    .line 277
    iget-object v0, v0, Ln;->c:Lz4;

    .line 278
    .line 279
    sget-object v4, Lu4;->e:Lu4;

    .line 280
    .line 281
    invoke-virtual {v0, v4}, Lz4;->j(Lx4;)V

    .line 282
    .line 283
    .line 284
    invoke-static {v0, v15, v1}, Lk7;->g(Lz4;ILjava/lang/Object;)V

    .line 285
    .line 286
    .line 287
    invoke-static {v0, v15, v6}, Lk7;->f(Lz4;II)V

    .line 288
    .line 289
    .line 290
    iget v1, v0, Lz4;->i:I

    .line 291
    .line 292
    if-ne v1, v3, :cond_b

    .line 293
    .line 294
    iget v1, v0, Lz4;->j:I

    .line 295
    .line 296
    if-eq v1, v3, :cond_10

    .line 297
    .line 298
    :cond_b
    new-instance v1, Ljava/lang/StringBuilder;

    .line 299
    .line 300
    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V

    .line 301
    .line 302
    .line 303
    iget v3, v0, Lz4;->i:I

    .line 304
    .line 305
    and-int/2addr v3, v2

    .line 306
    if-eqz v3, :cond_c

    .line 307
    .line 308
    invoke-virtual {v4, v15}, Lu4;->b(I)Ljava/lang/String;

    .line 309
    .line 310
    .line 311
    move-result-object v3

    .line 312
    invoke-virtual {v1, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 313
    .line 314
    .line 315
    move v3, v2

    .line 316
    goto :goto_2

    .line 317
    :cond_c
    move v3, v15

    .line 318
    :goto_2
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 319
    .line 320
    .line 321
    move-result-object v1

    .line 322
    new-instance v5, Ljava/lang/StringBuilder;

    .line 323
    .line 324
    invoke-direct {v5}, Ljava/lang/StringBuilder;-><init>()V

    .line 325
    .line 326
    .line 327
    iget v0, v0, Lz4;->j:I

    .line 328
    .line 329
    and-int/2addr v0, v2

    .line 330
    if-eqz v0, :cond_e

    .line 331
    .line 332
    if-lez v3, :cond_d

    .line 333
    .line 334
    invoke-virtual {v5, v7}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 335
    .line 336
    .line 337
    :cond_d
    invoke-virtual {v4, v15}, Lu4;->c(I)Ljava/lang/String;

    .line 338
    .line 339
    .line 340
    move-result-object v0

    .line 341
    invoke-virtual {v5, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 342
    .line 343
    .line 344
    goto :goto_3

    .line 345
    :cond_e
    move v2, v15

    .line 346
    :goto_3
    invoke-virtual {v5}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 347
    .line 348
    .line 349
    move-result-object v0

    .line 350
    new-instance v5, Ljava/lang/StringBuilder;

    .line 351
    .line 352
    invoke-direct {v5, v14}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 353
    .line 354
    .line 355
    invoke-virtual {v5, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 356
    .line 357
    .line 358
    invoke-virtual {v5, v13}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 359
    .line 360
    .line 361
    invoke-virtual {v5, v3}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 362
    .line 363
    .line 364
    invoke-virtual {v5, v12}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 365
    .line 366
    .line 367
    invoke-static {v5, v1, v11, v2, v10}, Lw0;->c(Ljava/lang/StringBuilder;Ljava/lang/String;Ljava/lang/String;ILjava/lang/String;)V

    .line 368
    .line 369
    .line 370
    invoke-static {v5, v0, v9}, Lw0;->b(Ljava/lang/StringBuilder;Ljava/lang/String;Ljava/lang/String;)V

    .line 371
    .line 372
    .line 373
    throw v16

    .line 374
    :cond_f
    iget v0, v4, Le6;->i:I

    .line 375
    .line 376
    invoke-virtual {v4, v0}, Le6;->a(I)Le;

    .line 377
    .line 378
    .line 379
    move-result-object v0

    .line 380
    iget-object v3, v8, Lv0;->b:Ln;

    .line 381
    .line 382
    iget-object v3, v3, Ln;->c:Lz4;

    .line 383
    .line 384
    sget-object v4, Lh4;->c:Lh4;

    .line 385
    .line 386
    iget v5, v4, Lx4;->b:I

    .line 387
    .line 388
    invoke-virtual {v3, v4}, Lz4;->j(Lx4;)V

    .line 389
    .line 390
    .line 391
    invoke-static {v3, v15, v0}, Lk7;->g(Lz4;ILjava/lang/Object;)V

    .line 392
    .line 393
    .line 394
    invoke-static {v3, v2, v1}, Lk7;->g(Lz4;ILjava/lang/Object;)V

    .line 395
    .line 396
    .line 397
    iget v0, v3, Lz4;->i:I

    .line 398
    .line 399
    iget v1, v4, Lx4;->a:I

    .line 400
    .line 401
    invoke-static {v1}, Lz4;->e(I)I

    .line 402
    .line 403
    .line 404
    move-result v6

    .line 405
    if-ne v0, v6, :cond_11

    .line 406
    .line 407
    iget v0, v3, Lz4;->j:I

    .line 408
    .line 409
    invoke-static {v5}, Lz4;->e(I)I

    .line 410
    .line 411
    .line 412
    move-result v6

    .line 413
    if-ne v0, v6, :cond_11

    .line 414
    .line 415
    :cond_10
    return-void

    .line 416
    :cond_11
    new-instance v0, Ljava/lang/StringBuilder;

    .line 417
    .line 418
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V

    .line 419
    .line 420
    .line 421
    move v6, v15

    .line 422
    move v8, v6

    .line 423
    :goto_4
    if-ge v6, v1, :cond_14

    .line 424
    .line 425
    shl-int v17, v2, v6

    .line 426
    .line 427
    move/from16 v18, v2

    .line 428
    .line 429
    iget v2, v3, Lz4;->i:I

    .line 430
    .line 431
    and-int v17, v17, v2

    .line 432
    .line 433
    if-eqz v17, :cond_13

    .line 434
    .line 435
    if-lez v8, :cond_12

    .line 436
    .line 437
    invoke-virtual {v0, v7}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 438
    .line 439
    .line 440
    :cond_12
    invoke-virtual {v4, v6}, Lx4;->b(I)Ljava/lang/String;

    .line 441
    .line 442
    .line 443
    move-result-object v2

    .line 444
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 445
    .line 446
    .line 447
    add-int/lit8 v8, v8, 0x1

    .line 448
    .line 449
    :cond_13
    add-int/lit8 v6, v6, 0x1

    .line 450
    .line 451
    move/from16 v2, v18

    .line 452
    .line 453
    goto :goto_4

    .line 454
    :cond_14
    move/from16 v18, v2

    .line 455
    .line 456
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 457
    .line 458
    .line 459
    move-result-object v0

    .line 460
    new-instance v1, Ljava/lang/StringBuilder;

    .line 461
    .line 462
    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V

    .line 463
    .line 464
    .line 465
    move v2, v15

    .line 466
    :goto_5
    if-ge v15, v5, :cond_17

    .line 467
    .line 468
    shl-int v6, v18, v15

    .line 469
    .line 470
    move/from16 v17, v5

    .line 471
    .line 472
    iget v5, v3, Lz4;->j:I

    .line 473
    .line 474
    and-int/2addr v6, v5

    .line 475
    if-eqz v6, :cond_16

    .line 476
    .line 477
    if-lez v8, :cond_15

    .line 478
    .line 479
    invoke-virtual {v1, v7}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 480
    .line 481
    .line 482
    :cond_15
    invoke-virtual {v4, v15}, Lh4;->c(I)Ljava/lang/String;

    .line 483
    .line 484
    .line 485
    move-result-object v5

    .line 486
    invoke-virtual {v1, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 487
    .line 488
    .line 489
    add-int/lit8 v2, v2, 0x1

    .line 490
    .line 491
    :cond_16
    add-int/lit8 v15, v15, 0x1

    .line 492
    .line 493
    move/from16 v5, v17

    .line 494
    .line 495
    goto :goto_5

    .line 496
    :cond_17
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 497
    .line 498
    .line 499
    move-result-object v1

    .line 500
    new-instance v3, Ljava/lang/StringBuilder;

    .line 501
    .line 502
    invoke-direct {v3, v14}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 503
    .line 504
    .line 505
    invoke-virtual {v3, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 506
    .line 507
    .line 508
    invoke-virtual {v3, v13}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 509
    .line 510
    .line 511
    invoke-virtual {v3, v8}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 512
    .line 513
    .line 514
    invoke-virtual {v3, v12}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 515
    .line 516
    .line 517
    invoke-static {v3, v0, v11, v2, v10}, Lw0;->c(Ljava/lang/StringBuilder;Ljava/lang/String;Ljava/lang/String;ILjava/lang/String;)V

    .line 518
    .line 519
    .line 520
    invoke-static {v3, v1, v9}, Lw0;->b(Ljava/lang/StringBuilder;Ljava/lang/String;Ljava/lang/String;)V

    .line 521
    .line 522
    .line 523
    throw v16
.end method

.method public final J(I)I
    .registers 3

    .line 1
    if-gez p1, :cond_1

    .line 2
    .line 3
    iget-object p0, p0, Lx0;->l:Lm3;

    .line 4
    .line 5
    if-eqz p0, :cond_0

    .line 6
    .line 7
    invoke-virtual {p0, p1}, Lm3;->b(I)I

    .line 8
    .line 9
    .line 10
    move-result v0

    .line 11
    if-ltz v0, :cond_0

    .line 12
    .line 13
    invoke-virtual {p0, p1}, Lm3;->c(I)I

    .line 14
    .line 15
    .line 16
    move-result p0

    .line 17
    return p0

    .line 18
    :cond_0
    const/4 p0, 0x0

    .line 19
    return p0

    .line 20
    :cond_1
    iget-object v0, p0, Lx0;->k:[I

    .line 21
    .line 22
    if-eqz v0, :cond_2

    .line 23
    .line 24
    aget v0, v0, p1

    .line 25
    .line 26
    if-ltz v0, :cond_2

    .line 27
    .line 28
    return v0

    .line 29
    :cond_2
    iget-object p0, p0, Lx0;->w:Le6;

    .line 30
    .line 31
    iget-object p0, p0, Le6;->b:[I

    .line 32
    .line 33
    invoke-static {p0, p1}, Lf;->k([II)I

    .line 34
    .line 35
    .line 36
    move-result p0

    .line 37
    return p0
.end method

.method public final a()V
    .registers 4

    .line 1
    invoke-virtual {p0}, Lx0;->e()V

    .line 2
    .line 3
    .line 4
    iget-object v0, p0, Lx0;->e:Lm5;

    .line 5
    .line 6
    iget-object v0, v0, Lm5;->a:Ljava/util/ArrayList;

    .line 7
    .line 8
    invoke-virtual {v0}, Ljava/util/ArrayList;->clear()V

    .line 9
    .line 10
    .line 11
    iget-object v0, p0, Lx0;->j:Ll2;

    .line 12
    .line 13
    const/4 v1, 0x0

    .line 14
    iput v1, v0, Ll2;->b:I

    .line 15
    .line 16
    iget-object v0, p0, Lx0;->n:Ll2;

    .line 17
    .line 18
    iput v1, v0, Ll2;->b:I

    .line 19
    .line 20
    iget-object v0, p0, Lx0;->q:Ll2;

    .line 21
    .line 22
    iput v1, v0, Ll2;->b:I

    .line 23
    .line 24
    iget-object v0, p0, Lx0;->B:Lp1;

    .line 25
    .line 26
    iget-object v2, v0, Lp1;->d:Lz4;

    .line 27
    .line 28
    invoke-virtual {v2}, Lz4;->d()V

    .line 29
    .line 30
    .line 31
    iget-object v0, v0, Lp1;->c:Lz4;

    .line 32
    .line 33
    invoke-virtual {v0}, Lz4;->d()V

    .line 34
    .line 35
    .line 36
    iput v1, p0, Lx0;->D:I

    .line 37
    .line 38
    iput-boolean v1, p0, Lx0;->C:Z

    .line 39
    .line 40
    iput-boolean v1, p0, Lx0;->v:Z

    .line 41
    .line 42
    iget-object v0, p0, Lx0;->w:Le6;

    .line 43
    .line 44
    iget-boolean v1, v0, Le6;->f:Z

    .line 45
    .line 46
    if-nez v1, :cond_0

    .line 47
    .line 48
    invoke-virtual {v0}, Le6;->c()V

    .line 49
    .line 50
    .line 51
    :cond_0
    iget-object v0, p0, Lx0;->y:Lh6;

    .line 52
    .line 53
    iget-boolean v0, v0, Lh6;->w:Z

    .line 54
    .line 55
    if-nez v0, :cond_1

    .line 56
    .line 57
    invoke-virtual {p0}, Lx0;->n()V

    .line 58
    .line 59
    .line 60
    :cond_1
    return-void
.end method

.method public final b(I)Z
    .registers 4

    .line 1
    invoke-virtual {p0}, Lx0;->q()Ljava/lang/Object;

    .line 2
    .line 3
    .line 4
    move-result-object v0

    .line 5
    instance-of v1, v0, Ljava/lang/Integer;

    .line 6
    .line 7
    if-eqz v1, :cond_0

    .line 8
    .line 9
    check-cast v0, Ljava/lang/Number;

    .line 10
    .line 11
    invoke-virtual {v0}, Ljava/lang/Number;->intValue()I

    .line 12
    .line 13
    .line 14
    move-result v0

    .line 15
    if-ne p1, v0, :cond_0

    .line 16
    .line 17
    const/4 p0, 0x0

    .line 18
    return p0

    .line 19
    :cond_0
    invoke-static {p1}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    .line 20
    .line 21
    .line 22
    move-result-object p1

    .line 23
    invoke-virtual {p0, p1}, Lx0;->I(Ljava/lang/Object;)V

    .line 24
    .line 25
    .line 26
    const/4 p0, 0x1

    .line 27
    return p0
.end method

.method public final c(Ljava/lang/Object;)Z
    .registers 3

    .line 1
    invoke-virtual {p0}, Lx0;->q()Ljava/lang/Object;

    .line 2
    .line 3
    .line 4
    move-result-object v0

    .line 5
    invoke-static {v0, p1}, Lm2;->a(Ljava/lang/Object;Ljava/lang/Object;)Z

    .line 6
    .line 7
    .line 8
    move-result v0

    .line 9
    if-nez v0, :cond_0

    .line 10
    .line 11
    invoke-virtual {p0, p1}, Lx0;->I(Ljava/lang/Object;)V

    .line 12
    .line 13
    .line 14
    const/4 p0, 0x1

    .line 15
    return p0

    .line 16
    :cond_0
    const/4 p0, 0x0

    .line 17
    return p0
.end method

.method public final d(Ljava/lang/Object;)Z
    .registers 3

    .line 1
    invoke-virtual {p0}, Lx0;->q()Ljava/lang/Object;

    .line 2
    .line 3
    .line 4
    move-result-object v0

    .line 5
    if-eq v0, p1, :cond_0

    .line 6
    .line 7
    invoke-virtual {p0, p1}, Lx0;->I(Ljava/lang/Object;)V

    .line 8
    .line 9
    .line 10
    const/4 p0, 0x1

    .line 11
    return p0

    .line 12
    :cond_0
    const/4 p0, 0x0

    .line 13
    return p0
.end method

.method public final e()V
    .registers 5

    .line 1
    const/4 v0, 0x0

    .line 2
    iput-object v0, p0, Lx0;->f:Le5;

    .line 3
    .line 4
    const/4 v1, 0x0

    .line 5
    iput v1, p0, Lx0;->g:I

    .line 6
    .line 7
    iput v1, p0, Lx0;->h:I

    .line 8
    .line 9
    iput v1, p0, Lx0;->D:I

    .line 10
    .line 11
    iget-object v2, p0, Lx0;->z:Lv0;

    .line 12
    .line 13
    iput-boolean v1, v2, Lv0;->c:Z

    .line 14
    .line 15
    iget-object v3, v2, Lv0;->d:Ll2;

    .line 16
    .line 17
    iput v1, v3, Ll2;->b:I

    .line 18
    .line 19
    iput v1, v2, Lv0;->f:I

    .line 20
    .line 21
    iget-object v1, p0, Lx0;->u:Lm5;

    .line 22
    .line 23
    iget-object v1, v1, Lm5;->a:Ljava/util/ArrayList;

    .line 24
    .line 25
    invoke-virtual {v1}, Ljava/util/ArrayList;->clear()V

    .line 26
    .line 27
    .line 28
    iput-object v0, p0, Lx0;->k:[I

    .line 29
    .line 30
    iput-object v0, p0, Lx0;->l:Lm3;

    .line 31
    .line 32
    return-void
.end method

.method public final f(Lp5;)V
    .registers 20

    .line 1
    move-object/from16 v1, p0

    .line 2
    .line 3
    iget-object v0, v1, Lx0;->c:Ln;

    .line 4
    .line 5
    iget-object v0, v0, Ln;->c:Lz4;

    .line 6
    .line 7
    invoke-virtual {v0}, Lz4;->g()Z

    .line 8
    .line 9
    .line 10
    move-result v0

    .line 11
    if-eqz v0, :cond_9

    .line 12
    .line 13
    iget-boolean v0, v1, Lx0;->v:Z

    .line 14
    .line 15
    if-nez v0, :cond_8

    .line 16
    .line 17
    const-string v0, "Compose:recompose"

    .line 18
    .line 19
    invoke-static {v0}, Landroid/os/Trace;->beginSection(Ljava/lang/String;)V

    .line 20
    .line 21
    .line 22
    :try_start_0
    invoke-static {}, Lo6;->c()Ly3;

    .line 23
    .line 24
    .line 25
    move-result-object v0

    .line 26
    iget v0, v0, Ly3;->b:I

    .line 27
    .line 28
    iput v0, v1, Lx0;->r:I

    .line 29
    .line 30
    move-object/from16 v0, p1

    .line 31
    .line 32
    iget-object v0, v0, Lp5;->a:Ljava/lang/Object;

    .line 33
    .line 34
    check-cast v0, Ls3;

    .line 35
    .line 36
    iget-object v3, v0, Ls3;->b:[Ljava/lang/Object;

    .line 37
    .line 38
    iget-object v4, v0, Ls3;->c:[Ljava/lang/Object;

    .line 39
    .line 40
    iget-object v0, v0, Ls3;->a:[J

    .line 41
    .line 42
    array-length v5, v0
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_2

    .line 43
    add-int/lit8 v5, v5, -0x2

    .line 44
    .line 45
    iget-object v6, v1, Lx0;->m:Ljava/util/ArrayList;

    .line 46
    .line 47
    if-ltz v5, :cond_4

    .line 48
    .line 49
    const/4 v8, 0x0

    .line 50
    :goto_0
    :try_start_1
    aget-wide v9, v0, v8

    .line 51
    .line 52
    not-long v11, v9

    .line 53
    const/4 v13, 0x7

    .line 54
    shl-long/2addr v11, v13

    .line 55
    and-long/2addr v11, v9

    .line 56
    const-wide v13, -0x7f7f7f7f7f7f7f80L    # -2.937446524422997E-306

    .line 57
    .line 58
    .line 59
    .line 60
    .line 61
    and-long/2addr v11, v13

    .line 62
    cmp-long v11, v11, v13

    .line 63
    .line 64
    if-eqz v11, :cond_3

    .line 65
    .line 66
    sub-int v11, v8, v5

    .line 67
    .line 68
    not-int v11, v11

    .line 69
    ushr-int/lit8 v11, v11, 0x1f

    .line 70
    .line 71
    const/16 v12, 0x8

    .line 72
    .line 73
    rsub-int/lit8 v11, v11, 0x8

    .line 74
    .line 75
    const/4 v13, 0x0

    .line 76
    :goto_1
    if-ge v13, v11, :cond_2

    .line 77
    .line 78
    const-wide/16 v14, 0xff

    .line 79
    .line 80
    and-long/2addr v14, v9

    .line 81
    const-wide/16 v16, 0x80

    .line 82
    .line 83
    cmp-long v14, v14, v16

    .line 84
    .line 85
    if-gez v14, :cond_1

    .line 86
    .line 87
    shl-int/lit8 v14, v8, 0x3

    .line 88
    .line 89
    add-int/2addr v14, v13

    .line 90
    aget-object v15, v3, v14

    .line 91
    .line 92
    aget-object v14, v4, v14

    .line 93
    .line 94
    invoke-virtual {v15}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 95
    .line 96
    .line 97
    move-object/from16 v16, v15

    .line 98
    .line 99
    check-cast v16, Lo5;

    .line 100
    .line 101
    move-object v2, v15

    .line 102
    check-cast v2, Lo5;

    .line 103
    .line 104
    iget-object v2, v2, Lo5;->c:Le;

    .line 105
    .line 106
    if-eqz v2, :cond_1

    .line 107
    .line 108
    iget v2, v2, Le;->a:I

    .line 109
    .line 110
    check-cast v15, Lo5;

    .line 111
    .line 112
    sget-object v7, Ld1;->h:Ld1;

    .line 113
    .line 114
    if-ne v14, v7, :cond_0

    .line 115
    .line 116
    const/4 v14, 0x0

    .line 117
    :cond_0
    new-instance v7, Ln2;

    .line 118
    .line 119
    invoke-direct {v7, v15, v2, v14}, Ln2;-><init>(Lo5;ILjava/lang/Object;)V

    .line 120
    .line 121
    .line 122
    invoke-virtual {v6, v7}, Ljava/util/ArrayList;->add(Ljava/lang/Object;)Z

    .line 123
    .line 124
    .line 125
    :cond_1
    shr-long/2addr v9, v12

    .line 126
    add-int/lit8 v13, v13, 0x1

    .line 127
    .line 128
    goto :goto_1

    .line 129
    :cond_2
    if-ne v11, v12, :cond_4

    .line 130
    .line 131
    :cond_3
    if-eq v8, v5, :cond_4

    .line 132
    .line 133
    add-int/lit8 v8, v8, 0x1

    .line 134
    .line 135
    goto :goto_0

    .line 136
    :cond_4
    sget-object v0, Lm2;->c:Ly0;

    .line 137
    .line 138
    invoke-virtual {v6}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 139
    .line 140
    .line 141
    invoke-virtual {v6}, Ljava/util/ArrayList;->size()I

    .line 142
    .line 143
    .line 144
    move-result v2

    .line 145
    const/4 v3, 0x1

    .line 146
    if-le v2, v3, :cond_5

    .line 147
    .line 148
    invoke-static {v6, v0}, Ljava/util/Collections;->sort(Ljava/util/List;Ljava/util/Comparator;)V

    .line 149
    .line 150
    .line 151
    :cond_5
    const/4 v2, 0x0

    .line 152
    iput v2, v1, Lx0;->g:I

    .line 153
    .line 154
    iput-boolean v3, v1, Lx0;->v:Z
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_2

    .line 155
    .line 156
    :try_start_2
    invoke-virtual {v1}, Lx0;->E()V

    .line 157
    .line 158
    .line 159
    invoke-virtual {v1}, Lx0;->q()Ljava/lang/Object;

    .line 160
    .line 161
    .line 162
    move-result-object v0
    :try_end_2
    .catchall {:try_start_2 .. :try_end_2} :catchall_1

    .line 163
    sget-object v2, Lfx/kotlin/compose/ComposableSingletons$RunKt;->a:Le0;

    .line 164
    .line 165
    if-eq v0, v2, :cond_6

    .line 166
    .line 167
    :try_start_3
    invoke-virtual {v1, v2}, Lx0;->I(Ljava/lang/Object;)V

    .line 168
    .line 169
    .line 170
    :cond_6
    iget-object v0, v1, Lx0;->t:Ld1;

    .line 171
    .line 172
    sget-object v4, Lq6;->a:Lk3;

    .line 173
    .line 174
    invoke-virtual {v4}, Lk3;->a()Ljava/lang/Object;

    .line 175
    .line 176
    .line 177
    move-result-object v5

    .line 178
    check-cast v5, Lz3;

    .line 179
    .line 180
    if-nez v5, :cond_7

    .line 181
    .line 182
    new-instance v5, Lz3;

    .line 183
    .line 184
    const/4 v7, 0x0

    .line 185
    new-array v8, v7, [Ld1;

    .line 186
    .line 187
    invoke-direct {v5, v8}, Lz3;-><init>([Ljava/lang/Object;)V

    .line 188
    .line 189
    .line 190
    invoke-virtual {v4, v5}, Lk3;->b(Ljava/lang/Object;)V
    :try_end_3
    .catchall {:try_start_3 .. :try_end_3} :catchall_1

    .line 191
    .line 192
    .line 193
    :cond_7
    :try_start_4
    invoke-virtual {v5, v0}, Lz3;->a(Ljava/lang/Object;)V

    .line 194
    .line 195
    .line 196
    sget-object v0, Lm2;->a:Lf4;

    .line 197
    .line 198
    const/16 v4, 0xc8

    .line 199
    .line 200
    const/4 v7, 0x0

    .line 201
    invoke-virtual {v1, v4, v0, v7}, Lx0;->A(ILjava/lang/Object;Lf5;)V

    .line 202
    .line 203
    .line 204
    invoke-static {v1, v2}, Lf;->h(Lx0;Lu1;)V

    .line 205
    .line 206
    .line 207
    invoke-virtual {v1}, Lx0;->j()V
    :try_end_4
    .catchall {:try_start_4 .. :try_end_4} :catchall_0

    .line 208
    .line 209
    .line 210
    :try_start_5
    iget v0, v5, Lz3;->b:I

    .line 211
    .line 212
    sub-int/2addr v0, v3

    .line 213
    invoke-virtual {v5, v0}, Lz3;->c(I)V

    .line 214
    .line 215
    .line 216
    invoke-virtual {v1}, Lx0;->l()V
    :try_end_5
    .catchall {:try_start_5 .. :try_end_5} :catchall_1

    .line 217
    .line 218
    .line 219
    const/4 v2, 0x0

    .line 220
    :try_start_6
    iput-boolean v2, v1, Lx0;->v:Z

    .line 221
    .line 222
    invoke-virtual {v6}, Ljava/util/ArrayList;->clear()V

    .line 223
    .line 224
    .line 225
    iget-object v0, v1, Lx0;->y:Lh6;

    .line 226
    .line 227
    iget-boolean v0, v0, Lh6;->w:Z

    .line 228
    .line 229
    invoke-static {v0}, Lm2;->k(Z)V

    .line 230
    .line 231
    .line 232
    invoke-virtual {v1}, Lx0;->n()V
    :try_end_6
    .catchall {:try_start_6 .. :try_end_6} :catchall_2

    .line 233
    .line 234
    .line 235
    invoke-static {}, Landroid/os/Trace;->endSection()V

    .line 236
    .line 237
    .line 238
    return-void

    .line 239
    :catchall_0
    move-exception v0

    .line 240
    :try_start_7
    iget v2, v5, Lz3;->b:I

    .line 241
    .line 242
    sub-int/2addr v2, v3

    .line 243
    invoke-virtual {v5, v2}, Lz3;->c(I)V

    .line 244
    .line 245
    .line 246
    throw v0
    :try_end_7
    .catchall {:try_start_7 .. :try_end_7} :catchall_1

    .line 247
    :goto_2
    const/4 v2, 0x0

    .line 248
    goto :goto_3

    .line 249
    :catchall_1
    move-exception v0

    .line 250
    goto :goto_2

    .line 251
    :goto_3
    :try_start_8
    iput-boolean v2, v1, Lx0;->v:Z

    .line 252
    .line 253
    invoke-virtual {v6}, Ljava/util/ArrayList;->clear()V

    .line 254
    .line 255
    .line 256
    invoke-virtual {v1}, Lx0;->a()V

    .line 257
    .line 258
    .line 259
    iget-object v2, v1, Lx0;->y:Lh6;

    .line 260
    .line 261
    iget-boolean v2, v2, Lh6;->w:Z

    .line 262
    .line 263
    invoke-static {v2}, Lm2;->k(Z)V

    .line 264
    .line 265
    .line 266
    invoke-virtual {v1}, Lx0;->n()V

    .line 267
    .line 268
    .line 269
    throw v0
    :try_end_8
    .catchall {:try_start_8 .. :try_end_8} :catchall_2

    .line 270
    :catchall_2
    move-exception v0

    .line 271
    invoke-static {}, Landroid/os/Trace;->endSection()V

    .line 272
    .line 273
    .line 274
    throw v0

    .line 275
    :cond_8
    const-string v0, "Reentrant composition is not supported"

    .line 276
    .line 277
    invoke-static {v0}, Lm2;->b(Ljava/lang/String;)V

    .line 278
    .line 279
    .line 280
    const/16 v16, 0x0

    .line 281
    .line 282
    throw v16

    .line 283
    :cond_9
    const/16 v16, 0x0

    .line 284
    .line 285
    const-string v0, "Expected applyChanges() to have been called"

    .line 286
    .line 287
    invoke-static {v0}, Lm2;->b(Ljava/lang/String;)V

    .line 288
    .line 289
    .line 290
    throw v16
.end method

.method public final g(IIII)I
    .registers 10

    .line 1
    if-ne p1, p3, :cond_0

    .line 2
    .line 3
    return p4

    .line 4
    :cond_0
    iget-object v0, p0, Lx0;->w:Le6;

    .line 5
    .line 6
    iget-object v1, v0, Le6;->b:[I

    .line 7
    .line 8
    invoke-static {v1, p1}, Lf;->g([II)Z

    .line 9
    .line 10
    .line 11
    move-result v2

    .line 12
    const/4 v3, 0x0

    .line 13
    if-eqz v2, :cond_3

    .line 14
    .line 15
    invoke-virtual {v0, v1, p1}, Le6;->g([II)Ljava/lang/Object;

    .line 16
    .line 17
    .line 18
    move-result-object v0

    .line 19
    if-eqz v0, :cond_2

    .line 20
    .line 21
    instance-of v1, v0, Ljava/lang/Enum;

    .line 22
    .line 23
    if-eqz v1, :cond_1

    .line 24
    .line 25
    check-cast v0, Ljava/lang/Enum;

    .line 26
    .line 27
    invoke-virtual {v0}, Ljava/lang/Enum;->ordinal()I

    .line 28
    .line 29
    .line 30
    move-result v0

    .line 31
    goto :goto_0

    .line 32
    :cond_1
    invoke-virtual {v0}, Ljava/lang/Object;->hashCode()I

    .line 33
    .line 34
    .line 35
    move-result v0

    .line 36
    goto :goto_0

    .line 37
    :cond_2
    move v0, v3

    .line 38
    goto :goto_0

    .line 39
    :cond_3
    iget-object v2, v0, Le6;->b:[I

    .line 40
    .line 41
    mul-int/lit8 v4, p1, 0x5

    .line 42
    .line 43
    aget v2, v2, v4

    .line 44
    .line 45
    const/16 v4, 0xcf

    .line 46
    .line 47
    if-ne v2, v4, :cond_4

    .line 48
    .line 49
    invoke-virtual {v0, v1, p1}, Le6;->b([II)Ljava/lang/Object;

    .line 50
    .line 51
    .line 52
    move-result-object v0

    .line 53
    if-eqz v0, :cond_4

    .line 54
    .line 55
    sget-object v1, Lt0;->a:Ld1;

    .line 56
    .line 57
    invoke-virtual {v0, v1}, Ljava/lang/Object;->equals(Ljava/lang/Object;)Z

    .line 58
    .line 59
    .line 60
    move-result v1

    .line 61
    if-nez v1, :cond_4

    .line 62
    .line 63
    invoke-virtual {v0}, Ljava/lang/Object;->hashCode()I

    .line 64
    .line 65
    .line 66
    move-result v0

    .line 67
    goto :goto_0

    .line 68
    :cond_4
    move v0, v2

    .line 69
    :goto_0
    const v1, 0x78cc281

    .line 70
    .line 71
    .line 72
    if-ne v0, v1, :cond_5

    .line 73
    .line 74
    return v0

    .line 75
    :cond_5
    iget-object v1, p0, Lx0;->w:Le6;

    .line 76
    .line 77
    iget-object v1, v1, Le6;->b:[I

    .line 78
    .line 79
    mul-int/lit8 v2, p1, 0x5

    .line 80
    .line 81
    add-int/lit8 v2, v2, 0x2

    .line 82
    .line 83
    aget v1, v1, v2

    .line 84
    .line 85
    if-eq v1, p3, :cond_6

    .line 86
    .line 87
    invoke-virtual {p0, v1}, Lx0;->r(I)I

    .line 88
    .line 89
    .line 90
    move-result v2

    .line 91
    invoke-virtual {p0, v1, v2, p3, p4}, Lx0;->g(IIII)I

    .line 92
    .line 93
    .line 94
    move-result p4

    .line 95
    :cond_6
    iget-object p0, p0, Lx0;->w:Le6;

    .line 96
    .line 97
    iget-object p0, p0, Le6;->b:[I

    .line 98
    .line 99
    invoke-static {p0, p1}, Lf;->g([II)Z

    .line 100
    .line 101
    .line 102
    move-result p0

    .line 103
    if-eqz p0, :cond_7

    .line 104
    .line 105
    move p2, v3

    .line 106
    :cond_7
    const/4 p0, 0x3

    .line 107
    invoke-static {p4, p0}, Ljava/lang/Integer;->rotateLeft(II)I

    .line 108
    .line 109
    .line 110
    move-result p1

    .line 111
    xor-int/2addr p1, v0

    .line 112
    invoke-static {p1, p0}, Ljava/lang/Integer;->rotateLeft(II)I

    .line 113
    .line 114
    .line 115
    move-result p0

    .line 116
    xor-int/2addr p0, p2

    .line 117
    return p0
.end method

.method public final h()V
    .registers 2

    .line 1
    const-string v0, "Compose:Composer.dispose"

    .line 2
    .line 3
    invoke-static {v0}, Landroid/os/Trace;->beginSection(Ljava/lang/String;)V

    .line 4
    .line 5
    .line 6
    :try_start_0
    iget-object v0, p0, Lx0;->u:Lm5;

    .line 7
    .line 8
    iget-object v0, v0, Lm5;->a:Ljava/util/ArrayList;

    .line 9
    .line 10
    invoke-virtual {v0}, Ljava/util/ArrayList;->clear()V

    .line 11
    .line 12
    .line 13
    iget-object v0, p0, Lx0;->m:Ljava/util/ArrayList;

    .line 14
    .line 15
    invoke-virtual {v0}, Ljava/util/ArrayList;->clear()V

    .line 16
    .line 17
    .line 18
    iget-object v0, p0, Lx0;->c:Ln;

    .line 19
    .line 20
    iget-object v0, v0, Ln;->c:Lz4;

    .line 21
    .line 22
    invoke-virtual {v0}, Lz4;->d()V

    .line 23
    .line 24
    .line 25
    iget-object p0, p0, Lx0;->a:Lb4;

    .line 26
    .line 27
    invoke-virtual {p0}, Lb4;->a()V
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 28
    .line 29
    .line 30
    invoke-static {}, Landroid/os/Trace;->endSection()V

    .line 31
    .line 32
    .line 33
    return-void

    .line 34
    :catchall_0
    move-exception p0

    .line 35
    invoke-static {}, Landroid/os/Trace;->endSection()V

    .line 36
    .line 37
    .line 38
    throw p0
.end method

.method public final i(II)V
    .registers 5

    .line 1
    if-lez p1, :cond_0

    .line 2
    .line 3
    if-eq p1, p2, :cond_0

    .line 4
    .line 5
    iget-object v0, p0, Lx0;->w:Le6;

    .line 6
    .line 7
    iget-object v0, v0, Le6;->b:[I

    .line 8
    .line 9
    mul-int/lit8 v1, p1, 0x5

    .line 10
    .line 11
    add-int/lit8 v1, v1, 0x2

    .line 12
    .line 13
    aget v0, v0, v1

    .line 14
    .line 15
    invoke-virtual {p0, v0, p2}, Lx0;->i(II)V

    .line 16
    .line 17
    .line 18
    iget-object p2, p0, Lx0;->w:Le6;

    .line 19
    .line 20
    iget-object p2, p2, Le6;->b:[I

    .line 21
    .line 22
    invoke-static {p2, p1}, Lf;->i([II)Z

    .line 23
    .line 24
    .line 25
    move-result p2

    .line 26
    if-eqz p2, :cond_0

    .line 27
    .line 28
    iget-object p2, p0, Lx0;->w:Le6;

    .line 29
    .line 30
    invoke-virtual {p2, p1}, Le6;->f(I)Ljava/lang/Object;

    .line 31
    .line 32
    .line 33
    move-result-object p1

    .line 34
    iget-object p0, p0, Lx0;->z:Lv0;

    .line 35
    .line 36
    invoke-virtual {p0}, Lv0;->c()V

    .line 37
    .line 38
    .line 39
    iget-object p0, p0, Lv0;->h:Lm5;

    .line 40
    .line 41
    iget-object p0, p0, Lm5;->a:Ljava/util/ArrayList;

    .line 42
    .line 43
    invoke-virtual {p0, p1}, Ljava/util/ArrayList;->add(Ljava/lang/Object;)Z

    .line 44
    .line 45
    .line 46
    :cond_0
    return-void
.end method

.method public final j()V
    .registers 45

    move-object/from16 v0, p0

    .line 1
    iget-object v1, v0, Lx0;->j:Ll2;

    iget-object v2, v1, Ll2;->a:[I

    .line 2
    iget v3, v1, Ll2;->b:I

    const/4 v4, 0x2

    sub-int/2addr v3, v4

    aget v2, v2, v3

    const/4 v3, 0x1

    sub-int/2addr v2, v3

    .line 3
    iget-boolean v5, v0, Lx0;->C:Z

    .line 4
    sget-object v7, Lt0;->a:Ld1;

    const/16 v8, 0xcf

    const/4 v10, 0x3

    if-eqz v5, :cond_5

    .line 5
    iget-object v5, v0, Lx0;->y:Lh6;

    .line 6
    iget v11, v5, Lh6;->v:I

    .line 7
    iget-object v12, v5, Lh6;->b:[I

    invoke-virtual {v5, v11}, Lh6;->p(I)I

    move-result v5

    mul-int/lit8 v5, v5, 0x5

    .line 8
    aget v5, v12, v5

    .line 9
    iget-object v12, v0, Lx0;->y:Lh6;

    .line 10
    invoke-virtual {v12, v11}, Lh6;->p(I)I

    move-result v13

    .line 11
    iget-object v14, v12, Lh6;->b:[I

    .line 12
    invoke-static {v14, v13}, Lf;->g([II)Z

    move-result v14

    if-eqz v14, :cond_0

    .line 13
    iget-object v14, v12, Lh6;->c:[Ljava/lang/Object;

    iget-object v12, v12, Lh6;->b:[I

    mul-int/lit8 v13, v13, 0x5

    add-int/lit8 v15, v13, 0x4

    .line 14
    aget v15, v12, v15

    add-int/2addr v13, v3

    .line 15
    aget v12, v12, v13

    shr-int/lit8 v12, v12, 0x1e

    packed-switch v12, :pswitch_data_0

    move v12, v10

    goto :goto_0

    :pswitch_0
    move v12, v4

    goto :goto_0

    :pswitch_1
    move v12, v3

    goto :goto_0

    :pswitch_2
    const/4 v12, 0x0

    :goto_0
    add-int/2addr v12, v15

    .line 16
    aget-object v12, v14, v12

    goto :goto_1

    :cond_0
    const/4 v12, 0x0

    .line 17
    :goto_1
    iget-object v13, v0, Lx0;->y:Lh6;

    .line 18
    invoke-virtual {v13, v11}, Lh6;->p(I)I

    move-result v11

    .line 19
    iget-object v14, v13, Lh6;->b:[I

    .line 20
    invoke-static {v14, v11}, Lf;->f([II)Z

    move-result v14

    if-eqz v14, :cond_1

    .line 21
    iget-object v14, v13, Lh6;->c:[Ljava/lang/Object;

    iget-object v15, v13, Lh6;->b:[I

    .line 22
    invoke-virtual {v13, v15, v11}, Lh6;->f([II)I

    move-result v13

    mul-int/lit8 v11, v11, 0x5

    add-int/2addr v11, v3

    .line 23
    aget v11, v15, v11

    shr-int/lit8 v11, v11, 0x1d

    packed-switch v11, :pswitch_data_1

    move v11, v10

    goto :goto_2

    :pswitch_3
    move v11, v4

    goto :goto_2

    :pswitch_4
    move v11, v3

    goto :goto_2

    :pswitch_5
    const/4 v11, 0x0

    :goto_2
    add-int/2addr v11, v13

    .line 24
    aget-object v11, v14, v11

    goto :goto_3

    :cond_1
    move-object v11, v7

    :goto_3
    if-nez v12, :cond_3

    if-eqz v11, :cond_2

    if-ne v5, v8, :cond_2

    .line 25
    invoke-virtual {v11, v7}, Ljava/lang/Object;->equals(Ljava/lang/Object;)Z

    move-result v7

    if-nez v7, :cond_2

    .line 26
    invoke-virtual {v11}, Ljava/lang/Object;->hashCode()I

    move-result v5

    .line 27
    iget v7, v0, Lx0;->D:I

    xor-int/2addr v7, v2

    .line 28
    invoke-static {v7, v10}, Ljava/lang/Integer;->rotateRight(II)I

    move-result v2

    .line 29
    invoke-static {v5}, Ljava/lang/Integer;->hashCode(I)I

    move-result v5

    xor-int/2addr v2, v5

    .line 30
    invoke-static {v2, v10}, Ljava/lang/Integer;->rotateRight(II)I

    move-result v2

    .line 31
    iput v2, v0, Lx0;->D:I

    goto/16 :goto_8

    .line 32
    :cond_2
    iget v7, v0, Lx0;->D:I

    xor-int/2addr v7, v2

    .line 33
    invoke-static {v7, v10}, Ljava/lang/Integer;->rotateRight(II)I

    move-result v2

    .line 34
    invoke-static {v5}, Ljava/lang/Integer;->hashCode(I)I

    move-result v5

    xor-int/2addr v2, v5

    .line 35
    invoke-static {v2, v10}, Ljava/lang/Integer;->rotateRight(II)I

    move-result v2

    .line 36
    :goto_4
    iput v2, v0, Lx0;->D:I

    goto/16 :goto_8

    .line 37
    :cond_3
    instance-of v2, v12, Ljava/lang/Enum;

    if-eqz v2, :cond_4

    .line 38
    check-cast v12, Ljava/lang/Enum;

    invoke-virtual {v12}, Ljava/lang/Enum;->ordinal()I

    move-result v2

    .line 39
    :goto_5
    iget v5, v0, Lx0;->D:I

    .line 40
    invoke-static {v5, v10}, Ljava/lang/Integer;->rotateRight(II)I

    move-result v5

    .line 41
    invoke-static {v2}, Ljava/lang/Integer;->hashCode(I)I

    move-result v2

    xor-int/2addr v5, v2

    .line 42
    invoke-static {v5, v10}, Ljava/lang/Integer;->rotateRight(II)I

    move-result v2

    goto :goto_4

    .line 43
    :cond_4
    invoke-virtual {v12}, Ljava/lang/Object;->hashCode()I

    move-result v2

    goto :goto_5

    .line 44
    :cond_5
    iget-object v5, v0, Lx0;->w:Le6;

    .line 45
    iget v11, v5, Le6;->i:I

    .line 46
    iget-object v12, v5, Le6;->b:[I

    mul-int/lit8 v13, v11, 0x5

    .line 47
    aget v13, v12, v13

    .line 48
    invoke-virtual {v5, v12, v11}, Le6;->g([II)Ljava/lang/Object;

    move-result-object v5

    .line 49
    iget-object v12, v0, Lx0;->w:Le6;

    .line 50
    iget-object v14, v12, Le6;->b:[I

    .line 51
    invoke-virtual {v12, v14, v11}, Le6;->b([II)Ljava/lang/Object;

    move-result-object v11

    if-nez v5, :cond_7

    if-eqz v11, :cond_6

    if-ne v13, v8, :cond_6

    .line 52
    invoke-virtual {v11, v7}, Ljava/lang/Object;->equals(Ljava/lang/Object;)Z

    move-result v5

    if-nez v5, :cond_6

    .line 53
    invoke-virtual {v11}, Ljava/lang/Object;->hashCode()I

    move-result v5

    .line 54
    iget v7, v0, Lx0;->D:I

    xor-int/2addr v7, v2

    .line 55
    invoke-static {v7, v10}, Ljava/lang/Integer;->rotateRight(II)I

    move-result v2

    .line 56
    invoke-static {v5}, Ljava/lang/Integer;->hashCode(I)I

    move-result v5

    xor-int/2addr v2, v5

    .line 57
    invoke-static {v2, v10}, Ljava/lang/Integer;->rotateRight(II)I

    move-result v2

    .line 58
    iput v2, v0, Lx0;->D:I

    goto :goto_8

    .line 59
    :cond_6
    iget v5, v0, Lx0;->D:I

    xor-int/2addr v5, v2

    .line 60
    invoke-static {v5, v10}, Ljava/lang/Integer;->rotateRight(II)I

    move-result v2

    .line 61
    invoke-static {v13}, Ljava/lang/Integer;->hashCode(I)I

    move-result v5

    xor-int/2addr v2, v5

    .line 62
    invoke-static {v2, v10}, Ljava/lang/Integer;->rotateRight(II)I

    move-result v2

    .line 63
    :goto_6
    iput v2, v0, Lx0;->D:I

    goto :goto_8

    .line 64
    :cond_7
    instance-of v2, v5, Ljava/lang/Enum;

    if-eqz v2, :cond_8

    .line 65
    check-cast v5, Ljava/lang/Enum;

    invoke-virtual {v5}, Ljava/lang/Enum;->ordinal()I

    move-result v2

    .line 66
    :goto_7
    iget v5, v0, Lx0;->D:I

    .line 67
    invoke-static {v5, v10}, Ljava/lang/Integer;->rotateRight(II)I

    move-result v5

    .line 68
    invoke-static {v2}, Ljava/lang/Integer;->hashCode(I)I

    move-result v2

    xor-int/2addr v5, v2

    .line 69
    invoke-static {v5, v10}, Ljava/lang/Integer;->rotateRight(II)I

    move-result v2

    goto :goto_6

    .line 70
    :cond_8
    invoke-virtual {v5}, Ljava/lang/Object;->hashCode()I

    move-result v2

    goto :goto_7

    .line 71
    :goto_8
    iget v2, v0, Lx0;->h:I

    .line 72
    iget-object v5, v0, Lx0;->f:Le5;

    .line 73
    iget-object v7, v0, Lx0;->m:Ljava/util/ArrayList;

    iget-object v11, v0, Lx0;->z:Lv0;

    if-eqz v5, :cond_24

    iget-object v12, v5, Le5;->e:Lo3;

    iget v13, v5, Le5;->b:I

    iget-object v14, v5, Le5;->a:Ljava/util/ArrayList;

    invoke-virtual {v14}, Ljava/util/ArrayList;->size()I

    move-result v15

    if-lez v15, :cond_24

    .line 74
    iget-object v15, v5, Le5;->d:Ljava/util/ArrayList;

    const/16 v16, 0x0

    .line 75
    new-instance v6, Ljava/util/HashSet;

    move/from16 v17, v10

    invoke-virtual {v15}, Ljava/util/ArrayList;->size()I

    move-result v10

    invoke-direct {v6, v10}, Ljava/util/HashSet;-><init>(I)V

    .line 76
    invoke-interface {v15}, Ljava/util/List;->size()I

    move-result v10

    const/4 v8, 0x0

    const/16 v18, -0x1

    :goto_9
    move/from16 v19, v4

    if-ge v8, v10, :cond_9

    .line 77
    invoke-interface {v15, v8}, Ljava/util/List;->get(I)Ljava/lang/Object;

    move-result-object v4

    .line 78
    invoke-virtual {v6, v4}, Ljava/util/HashSet;->add(Ljava/lang/Object;)Z

    add-int/lit8 v8, v8, 0x1

    move/from16 v4, v19

    goto :goto_9

    .line 79
    :cond_9
    new-instance v4, Ljava/util/LinkedHashSet;

    invoke-direct {v4}, Ljava/util/LinkedHashSet;-><init>()V

    .line 80
    invoke-virtual {v15}, Ljava/util/ArrayList;->size()I

    move-result v8

    .line 81
    invoke-virtual {v14}, Ljava/util/ArrayList;->size()I

    move-result v10

    const/4 v3, 0x0

    const/16 v21, 0x0

    const/16 v22, 0x0

    :goto_a
    if-ge v3, v10, :cond_23

    .line 82
    invoke-virtual {v14, v3}, Ljava/util/ArrayList;->get(I)Ljava/lang/Object;

    move-result-object v23

    move-object/from16 v9, v23

    check-cast v9, Ld3;

    .line 83
    invoke-virtual {v6, v9}, Ljava/util/HashSet;->contains(Ljava/lang/Object;)Z

    move-result v23

    if-nez v23, :cond_c

    move-object/from16 v23, v1

    .line 84
    iget v1, v9, Ld3;->c:I

    .line 85
    invoke-virtual {v12, v1}, Lo3;->b(I)Ljava/lang/Object;

    move-result-object v1

    check-cast v1, Lb2;

    if-eqz v1, :cond_a

    .line 86
    iget v1, v1, Lb2;->b:I

    move/from16 v24, v1

    goto :goto_b

    :cond_a
    move/from16 v24, v18

    .line 87
    :goto_b
    iget v1, v9, Ld3;->c:I

    move/from16 v25, v3

    add-int v3, v24, v13

    .line 88
    iget v9, v9, Ld3;->d:I

    .line 89
    invoke-virtual {v11, v3, v9}, Lv0;->e(II)V

    const/4 v3, 0x0

    .line 90
    invoke-virtual {v5, v1, v3}, Le5;->a(II)Z

    .line 91
    iget v3, v11, Lv0;->f:I

    .line 92
    iget-object v9, v11, Lv0;->a:Lx0;

    .line 93
    iget-object v9, v9, Lx0;->w:Le6;

    .line 94
    iget v9, v9, Le6;->g:I

    sub-int v9, v1, v9

    add-int/2addr v9, v3

    .line 95
    iput v9, v11, Lv0;->f:I

    .line 96
    iget-object v3, v0, Lx0;->w:Le6;

    invoke-virtual {v3, v1}, Le6;->h(I)V

    .line 97
    invoke-virtual {v0}, Lx0;->s()V

    .line 98
    iget-object v3, v0, Lx0;->w:Le6;

    invoke-virtual {v3}, Le6;->i()I

    .line 99
    iget-object v3, v0, Lx0;->w:Le6;

    .line 100
    iget-object v3, v3, Le6;->b:[I

    mul-int/lit8 v9, v1, 0x5

    add-int/lit8 v9, v9, 0x3

    .line 101
    aget v3, v3, v9

    add-int/2addr v3, v1

    .line 102
    invoke-static {v7, v1, v3}, Lm2;->j(Ljava/util/ArrayList;II)V

    :cond_b
    add-int/lit8 v3, v25, 0x1

    :goto_c
    move-object/from16 v1, v23

    goto :goto_a

    :cond_c
    move-object/from16 v23, v1

    move/from16 v25, v3

    .line 103
    invoke-interface {v4, v9}, Ljava/util/Set;->contains(Ljava/lang/Object;)Z

    move-result v1

    if-nez v1, :cond_b

    move/from16 v1, v21

    if-ge v1, v8, :cond_22

    .line 104
    invoke-virtual {v15, v1}, Ljava/util/ArrayList;->get(I)Ljava/lang/Object;

    move-result-object v3

    check-cast v3, Ld3;

    if-eq v3, v9, :cond_20

    .line 105
    iget v9, v3, Ld3;->c:I

    .line 106
    invoke-virtual {v12, v9}, Lo3;->b(I)Ljava/lang/Object;

    move-result-object v9

    check-cast v9, Lb2;

    if-eqz v9, :cond_d

    .line 107
    iget v9, v9, Lb2;->b:I

    goto :goto_d

    :cond_d
    move/from16 v9, v18

    .line 108
    :goto_d
    invoke-interface {v4, v3}, Ljava/util/Set;->add(Ljava/lang/Object;)Z

    move/from16 v21, v1

    move/from16 v1, v22

    move-object/from16 v22, v4

    if-eq v9, v1, :cond_1d

    .line 109
    iget v4, v3, Ld3;->c:I

    .line 110
    invoke-virtual {v12, v4}, Lo3;->b(I)Ljava/lang/Object;

    move-result-object v4

    check-cast v4, Lb2;

    if-eqz v4, :cond_e

    .line 111
    iget v4, v4, Lb2;->c:I

    :goto_e
    move-object/from16 v24, v5

    goto :goto_f

    .line 112
    :cond_e
    iget v4, v3, Ld3;->d:I

    goto :goto_e

    :goto_f
    add-int v5, v9, v13

    move-object/from16 v26, v6

    add-int v6, v1, v13

    move/from16 v27, v8

    if-lez v4, :cond_11

    .line 113
    iget v8, v11, Lv0;->l:I

    if-lez v8, :cond_f

    move/from16 v28, v8

    .line 114
    iget v8, v11, Lv0;->j:I

    move/from16 v29, v10

    sub-int v10, v5, v28

    if-ne v8, v10, :cond_10

    iget v8, v11, Lv0;->k:I

    sub-int v10, v6, v28

    if-ne v8, v10, :cond_10

    add-int v8, v28, v4

    .line 115
    iput v8, v11, Lv0;->l:I

    goto :goto_10

    :cond_f
    move/from16 v29, v10

    .line 116
    :cond_10
    invoke-virtual {v11}, Lv0;->c()V

    .line 117
    iput v5, v11, Lv0;->j:I

    .line 118
    iput v6, v11, Lv0;->k:I

    .line 119
    iput v4, v11, Lv0;->l:I

    goto :goto_10

    :cond_11
    move/from16 v29, v10

    .line 120
    invoke-virtual {v11}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    :goto_10
    const-wide/16 v30, 0xff

    const-wide v32, -0x7f7f7f7f7f7f7f80L    # -2.937446524422997E-306

    if-le v9, v1, :cond_17

    const-wide/16 v34, 0x80

    .line 121
    iget-object v5, v12, Lo3;->c:[Ljava/lang/Object;

    .line 122
    iget-object v6, v12, Lo3;->a:[J

    const/16 v28, 0x7

    .line 123
    array-length v8, v6

    add-int/lit8 v8, v8, -0x2

    if-ltz v8, :cond_1e

    move/from16 v37, v4

    move-object/from16 v38, v5

    const/4 v10, 0x0

    :goto_11
    const/16 v36, 0x8

    .line 124
    aget-wide v4, v6, v10

    move/from16 v39, v13

    move-object/from16 v40, v14

    not-long v13, v4

    shl-long v13, v13, v28

    and-long/2addr v13, v4

    and-long v13, v13, v32

    cmp-long v13, v13, v32

    if-eqz v13, :cond_16

    sub-int v13, v10, v8

    not-int v13, v13

    ushr-int/lit8 v13, v13, 0x1f

    rsub-int/lit8 v13, v13, 0x8

    const/4 v14, 0x0

    :goto_12
    if-ge v14, v13, :cond_15

    and-long v41, v4, v30

    cmp-long v41, v41, v34

    if-gez v41, :cond_13

    shl-int/lit8 v41, v10, 0x3

    add-int v41, v41, v14

    .line 125
    aget-object v41, v38, v41

    move-wide/from16 v42, v4

    move-object/from16 v4, v41

    check-cast v4, Lb2;

    .line 126
    iget v5, v4, Lb2;->b:I

    move-object/from16 v41, v6

    if-gt v9, v5, :cond_12

    add-int v6, v9, v37

    if-ge v5, v6, :cond_12

    sub-int/2addr v5, v9

    add-int/2addr v5, v1

    .line 127
    iput v5, v4, Lb2;->b:I

    goto :goto_13

    :cond_12
    if-gt v1, v5, :cond_14

    if-ge v5, v9, :cond_14

    add-int v5, v5, v37

    .line 128
    iput v5, v4, Lb2;->b:I

    goto :goto_13

    :cond_13
    move-wide/from16 v42, v4

    move-object/from16 v41, v6

    :cond_14
    :goto_13
    shr-long v4, v42, v36

    add-int/lit8 v14, v14, 0x1

    move-object/from16 v6, v41

    goto :goto_12

    :cond_15
    move-object/from16 v41, v6

    move/from16 v4, v36

    if-ne v13, v4, :cond_1f

    goto :goto_14

    :cond_16
    move-object/from16 v41, v6

    :goto_14
    if-eq v10, v8, :cond_1f

    add-int/lit8 v10, v10, 0x1

    move/from16 v13, v39

    move-object/from16 v14, v40

    move-object/from16 v6, v41

    goto :goto_11

    :cond_17
    move/from16 v37, v4

    move/from16 v39, v13

    move-object/from16 v40, v14

    const/16 v28, 0x7

    const-wide/16 v34, 0x80

    if-le v1, v9, :cond_1f

    .line 129
    iget-object v4, v12, Lo3;->c:[Ljava/lang/Object;

    .line 130
    iget-object v5, v12, Lo3;->a:[J

    .line 131
    array-length v6, v5

    add-int/lit8 v6, v6, -0x2

    if-ltz v6, :cond_1f

    const/4 v8, 0x0

    .line 132
    :goto_15
    aget-wide v13, v5, v8

    move-object v10, v4

    move-object/from16 v38, v5

    not-long v4, v13

    shl-long v4, v4, v28

    and-long/2addr v4, v13

    and-long v4, v4, v32

    cmp-long v4, v4, v32

    if-eqz v4, :cond_1c

    sub-int v4, v8, v6

    not-int v4, v4

    ushr-int/lit8 v4, v4, 0x1f

    const/16 v36, 0x8

    rsub-int/lit8 v4, v4, 0x8

    const/4 v5, 0x0

    :goto_16
    if-ge v5, v4, :cond_1b

    and-long v41, v13, v30

    cmp-long v41, v41, v34

    if-gez v41, :cond_1a

    shl-int/lit8 v41, v8, 0x3

    add-int v41, v41, v5

    .line 133
    aget-object v41, v10, v41

    move/from16 v42, v5

    move-object/from16 v5, v41

    check-cast v5, Lb2;

    move-object/from16 v41, v10

    .line 134
    iget v10, v5, Lb2;->b:I

    move/from16 v43, v9

    if-gt v9, v10, :cond_18

    add-int v9, v43, v37

    if-ge v10, v9, :cond_18

    sub-int v10, v10, v43

    add-int/2addr v10, v1

    .line 135
    iput v10, v5, Lb2;->b:I

    goto :goto_17

    :cond_18
    add-int/lit8 v9, v43, 0x1

    if-gt v9, v10, :cond_19

    if-ge v10, v1, :cond_19

    sub-int v10, v10, v37

    .line 136
    iput v10, v5, Lb2;->b:I

    :cond_19
    :goto_17
    const/16 v5, 0x8

    goto :goto_18

    :cond_1a
    move/from16 v42, v5

    move/from16 v43, v9

    move-object/from16 v41, v10

    goto :goto_17

    :goto_18
    shr-long/2addr v13, v5

    add-int/lit8 v9, v42, 0x1

    move v5, v9

    move-object/from16 v10, v41

    move/from16 v9, v43

    goto :goto_16

    :cond_1b
    move/from16 v43, v9

    move-object/from16 v41, v10

    const/16 v5, 0x8

    if-ne v4, v5, :cond_1f

    goto :goto_19

    :cond_1c
    move/from16 v43, v9

    move-object/from16 v41, v10

    :goto_19
    if-eq v8, v6, :cond_1f

    add-int/lit8 v8, v8, 0x1

    move-object/from16 v5, v38

    move-object/from16 v4, v41

    move/from16 v9, v43

    goto :goto_15

    :cond_1d
    move-object/from16 v24, v5

    move-object/from16 v26, v6

    move/from16 v27, v8

    move/from16 v29, v10

    :cond_1e
    move/from16 v39, v13

    move-object/from16 v40, v14

    :cond_1f
    move/from16 v4, v25

    goto :goto_1a

    :cond_20
    move/from16 v21, v1

    move-object/from16 v24, v5

    move-object/from16 v26, v6

    move/from16 v27, v8

    move/from16 v29, v10

    move/from16 v39, v13

    move-object/from16 v40, v14

    move/from16 v1, v22

    move-object/from16 v22, v4

    add-int/lit8 v4, v25, 0x1

    :goto_1a
    add-int/lit8 v21, v21, 0x1

    .line 137
    iget v5, v3, Ld3;->c:I

    .line 138
    invoke-virtual {v12, v5}, Lo3;->b(I)Ljava/lang/Object;

    move-result-object v5

    check-cast v5, Lb2;

    if-eqz v5, :cond_21

    .line 139
    iget v3, v5, Lb2;->c:I

    goto :goto_1b

    .line 140
    :cond_21
    iget v3, v3, Ld3;->d:I

    :goto_1b
    add-int/2addr v1, v3

    move v3, v4

    move-object/from16 v4, v22

    move-object/from16 v5, v24

    move-object/from16 v6, v26

    move/from16 v8, v27

    move/from16 v10, v29

    move/from16 v13, v39

    move-object/from16 v14, v40

    move/from16 v22, v1

    goto/16 :goto_c

    :cond_22
    move/from16 v21, v1

    move-object/from16 v1, v23

    move/from16 v3, v25

    goto/16 :goto_a

    :cond_23
    move-object/from16 v23, v1

    move-object/from16 v40, v14

    .line 141
    invoke-virtual {v11}, Lv0;->c()V

    .line 142
    invoke-virtual/range {v40 .. v40}, Ljava/util/ArrayList;->size()I

    move-result v1

    if-lez v1, :cond_25

    .line 143
    iget-object v1, v0, Lx0;->w:Le6;

    .line 144
    iget v3, v1, Le6;->h:I

    .line 145
    iget v4, v11, Lv0;->f:I

    .line 146
    iget-object v5, v11, Lv0;->a:Lx0;

    .line 147
    iget-object v5, v5, Lx0;->w:Le6;

    .line 148
    iget v5, v5, Le6;->g:I

    sub-int/2addr v3, v5

    add-int/2addr v3, v4

    .line 149
    iput v3, v11, Lv0;->f:I

    .line 150
    invoke-virtual {v1}, Le6;->j()V

    goto :goto_1c

    :cond_24
    move-object/from16 v23, v1

    move/from16 v19, v4

    move/from16 v17, v10

    const/16 v16, 0x0

    const/16 v18, -0x1

    .line 151
    :cond_25
    :goto_1c
    iget v1, v0, Lx0;->g:I

    .line 152
    :goto_1d
    iget-object v3, v0, Lx0;->w:Le6;

    .line 153
    iget v4, v3, Le6;->k:I

    if-gtz v4, :cond_26

    .line 154
    iget v5, v3, Le6;->g:I

    iget v6, v3, Le6;->h:I

    if-ne v5, v6, :cond_6a

    .line 155
    :cond_26
    iget-boolean v1, v0, Lx0;->C:Z

    const/4 v5, -0x2

    .line 156
    const-string v6, ", "

    const-string v7, "Error while pushing "

    const-string v8, ". Not all arguments were provided. Missing "

    const-string v9, " int arguments ("

    const-string v10, ") and "

    const-string v12, " object arguments ("

    const-string v13, ")."

    if-eqz v1, :cond_4d

    if-lez v4, :cond_4c

    add-int/lit8 v4, v4, -0x1

    .line 157
    iput v4, v3, Le6;->k:I

    .line 158
    iget-object v3, v0, Lx0;->y:Lh6;

    .line 159
    iget v4, v3, Lh6;->v:I

    .line 160
    invoke-virtual {v3}, Lh6;->i()V

    .line 161
    iget-object v3, v0, Lx0;->w:Le6;

    .line 162
    iget v3, v3, Le6;->k:I

    if-lez v3, :cond_27

    move-object v14, v0

    move/from16 v22, v1

    move v15, v2

    goto/16 :goto_35

    :cond_27
    rsub-int/lit8 v3, v4, -0x2

    .line 163
    iget-object v4, v0, Lx0;->y:Lh6;

    invoke-virtual {v4}, Lh6;->j()V

    .line 164
    iget-object v4, v0, Lx0;->y:Lh6;

    const/4 v14, 0x1

    invoke-virtual {v4, v14}, Lh6;->e(Z)V

    .line 165
    iget-object v4, v0, Lx0;->A:Le;

    .line 166
    iget-object v14, v0, Lx0;->B:Lp1;

    .line 167
    iget-object v14, v14, Lp1;->c:Lz4;

    .line 168
    invoke-virtual {v14}, Lz4;->g()Z

    move-result v14

    .line 169
    iget-object v15, v0, Lx0;->x:Lf6;

    if-eqz v14, :cond_3a

    .line 170
    invoke-virtual {v11}, Lv0;->b()V

    const/4 v14, 0x0

    .line 171
    invoke-virtual {v11, v14}, Lv0;->d(Z)V

    .line 172
    iget-object v14, v11, Lv0;->d:Ll2;

    .line 173
    iget-object v5, v11, Lv0;->a:Lx0;

    .line 174
    iget-object v5, v5, Lx0;->w:Le6;

    move/from16 v22, v1

    .line 175
    iget v1, v5, Le6;->c:I

    if-lez v1, :cond_31

    .line 176
    iget v1, v5, Le6;->i:I

    move/from16 v24, v2

    const/4 v2, -0x2

    .line 177
    invoke-virtual {v14, v2}, Ll2;->a(I)I

    move-result v2

    if-eq v2, v1, :cond_30

    .line 178
    iget-boolean v2, v11, Lv0;->c:Z

    if-nez v2, :cond_28

    iget-boolean v2, v11, Lv0;->e:Z

    if-eqz v2, :cond_28

    const/4 v2, 0x0

    .line 179
    invoke-virtual {v11, v2}, Lv0;->d(Z)V

    .line 180
    iget-object v2, v11, Lv0;->b:Ln;

    .line 181
    iget-object v2, v2, Ln;->c:Lz4;

    move/from16 v17, v3

    .line 182
    sget-object v3, Lm4;->c:Lm4;

    invoke-virtual {v2, v3}, Lz4;->i(Lx4;)V

    const/4 v2, 0x1

    .line 183
    iput-boolean v2, v11, Lv0;->c:Z

    goto :goto_1e

    :cond_28
    move/from16 v17, v3

    :goto_1e
    if-lez v1, :cond_32

    .line 184
    invoke-virtual {v5, v1}, Le6;->a(I)Le;

    move-result-object v2

    .line 185
    invoke-virtual {v14, v1}, Ll2;->c(I)V

    const/4 v3, 0x0

    .line 186
    invoke-virtual {v11, v3}, Lv0;->d(Z)V

    .line 187
    iget-object v1, v11, Lv0;->b:Ln;

    .line 188
    iget-object v1, v1, Ln;->c:Lz4;

    .line 189
    sget-object v5, Ll4;->c:Ll4;

    iget v14, v5, Lx4;->b:I

    .line 190
    invoke-virtual {v1, v5}, Lz4;->j(Lx4;)V

    .line 191
    invoke-static {v1, v3, v2}, Lk7;->g(Lz4;ILjava/lang/Object;)V

    .line 192
    iget v2, v1, Lz4;->i:I

    .line 193
    iget v3, v5, Lx4;->a:I

    .line 194
    invoke-static {v3}, Lz4;->e(I)I

    move-result v0

    if-ne v2, v0, :cond_29

    .line 195
    iget v0, v1, Lz4;->j:I

    .line 196
    invoke-static {v14}, Lz4;->e(I)I

    move-result v2

    if-ne v0, v2, :cond_29

    const/4 v2, 0x1

    .line 197
    iput-boolean v2, v11, Lv0;->c:Z

    goto/16 :goto_22

    :cond_29
    const/4 v2, 0x1

    .line 198
    new-instance v0, Ljava/lang/StringBuilder;

    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V

    const/4 v4, 0x0

    const/4 v11, 0x0

    :goto_1f
    if-ge v4, v3, :cond_2c

    shl-int v15, v2, v4

    .line 199
    iget v2, v1, Lz4;->i:I

    and-int/2addr v15, v2

    if-eqz v15, :cond_2b

    if-lez v11, :cond_2a

    .line 200
    invoke-virtual {v0, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 201
    :cond_2a
    invoke-virtual {v5, v4}, Lx4;->b(I)Ljava/lang/String;

    move-result-object v2

    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    add-int/lit8 v11, v11, 0x1

    :cond_2b
    add-int/lit8 v4, v4, 0x1

    const/4 v2, 0x1

    goto :goto_1f

    .line 202
    :cond_2c
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    .line 203
    new-instance v2, Ljava/lang/StringBuilder;

    invoke-direct {v2}, Ljava/lang/StringBuilder;-><init>()V

    const/4 v3, 0x0

    const/4 v4, 0x0

    :goto_20
    if-ge v3, v14, :cond_2f

    const/16 v20, 0x1

    shl-int v15, v20, v3

    move/from16 v18, v14

    .line 204
    iget v14, v1, Lz4;->j:I

    and-int/2addr v15, v14

    if-eqz v15, :cond_2e

    if-lez v11, :cond_2d

    .line 205
    invoke-virtual {v2, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 206
    :cond_2d
    invoke-virtual {v5, v3}, Ll4;->c(I)Ljava/lang/String;

    move-result-object v14

    invoke-virtual {v2, v14}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    add-int/lit8 v4, v4, 0x1

    :cond_2e
    add-int/lit8 v3, v3, 0x1

    move/from16 v14, v18

    goto :goto_20

    .line 207
    :cond_2f
    invoke-virtual {v2}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v1

    .line 208
    new-instance v2, Ljava/lang/StringBuilder;

    invoke-direct {v2, v7}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    invoke-virtual {v2, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    invoke-virtual {v2, v8}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v2, v11}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v2, v9}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 209
    invoke-static {v2, v0, v10, v4, v12}, Lw0;->c(Ljava/lang/StringBuilder;Ljava/lang/String;Ljava/lang/String;ILjava/lang/String;)V

    invoke-static {v2, v1, v13}, Lw0;->b(Ljava/lang/StringBuilder;Ljava/lang/String;Ljava/lang/String;)V

    .line 210
    throw v16

    :cond_30
    :goto_21
    move/from16 v17, v3

    goto :goto_22

    :cond_31
    move/from16 v24, v2

    goto :goto_21

    .line 211
    :cond_32
    :goto_22
    invoke-virtual {v11}, Lv0;->c()V

    .line 212
    iget-object v0, v11, Lv0;->b:Ln;

    .line 213
    iget-object v0, v0, Ln;->c:Lz4;

    .line 214
    sget-object v1, Ln4;->c:Ln4;

    iget v2, v1, Lx4;->b:I

    .line 215
    invoke-virtual {v0, v1}, Lz4;->j(Lx4;)V

    const/4 v3, 0x0

    .line 216
    invoke-static {v0, v3, v4}, Lk7;->g(Lz4;ILjava/lang/Object;)V

    const/4 v14, 0x1

    .line 217
    invoke-static {v0, v14, v15}, Lk7;->g(Lz4;ILjava/lang/Object;)V

    .line 218
    iget v3, v0, Lz4;->i:I

    .line 219
    iget v4, v1, Lx4;->a:I

    .line 220
    invoke-static {v4}, Lz4;->e(I)I

    move-result v5

    if-ne v3, v5, :cond_33

    .line 221
    iget v3, v0, Lz4;->j:I

    .line 222
    invoke-static {v2}, Lz4;->e(I)I

    move-result v5

    if-ne v3, v5, :cond_33

    move-object/from16 v14, p0

    :goto_23
    const/4 v3, 0x0

    goto/16 :goto_29

    .line 223
    :cond_33
    new-instance v3, Ljava/lang/StringBuilder;

    invoke-direct {v3}, Ljava/lang/StringBuilder;-><init>()V

    const/4 v5, 0x0

    const/4 v11, 0x0

    :goto_24
    if-ge v5, v4, :cond_36

    const/16 v20, 0x1

    shl-int v14, v20, v5

    .line 224
    iget v15, v0, Lz4;->i:I

    and-int/2addr v14, v15

    if-eqz v14, :cond_35

    if-lez v11, :cond_34

    .line 225
    invoke-virtual {v3, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 226
    :cond_34
    invoke-virtual {v1, v5}, Lx4;->b(I)Ljava/lang/String;

    move-result-object v14

    invoke-virtual {v3, v14}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    add-int/lit8 v11, v11, 0x1

    :cond_35
    add-int/lit8 v5, v5, 0x1

    goto :goto_24

    .line 227
    :cond_36
    invoke-virtual {v3}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v3

    .line 228
    new-instance v4, Ljava/lang/StringBuilder;

    invoke-direct {v4}, Ljava/lang/StringBuilder;-><init>()V

    const/4 v5, 0x0

    const/4 v14, 0x0

    :goto_25
    if-ge v5, v2, :cond_39

    const/16 v20, 0x1

    shl-int v15, v20, v5

    move/from16 v18, v2

    .line 229
    iget v2, v0, Lz4;->j:I

    and-int/2addr v15, v2

    if-eqz v15, :cond_38

    if-lez v11, :cond_37

    .line 230
    invoke-virtual {v4, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 231
    :cond_37
    invoke-virtual {v1, v5}, Ln4;->c(I)Ljava/lang/String;

    move-result-object v2

    invoke-virtual {v4, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    add-int/lit8 v14, v14, 0x1

    :cond_38
    add-int/lit8 v5, v5, 0x1

    move/from16 v2, v18

    goto :goto_25

    .line 232
    :cond_39
    invoke-virtual {v4}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    .line 233
    new-instance v2, Ljava/lang/StringBuilder;

    invoke-direct {v2, v7}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    invoke-virtual {v2, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    invoke-virtual {v2, v8}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v2, v11}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v2, v9}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 234
    invoke-static {v2, v3, v10, v14, v12}, Lw0;->c(Ljava/lang/StringBuilder;Ljava/lang/String;Ljava/lang/String;ILjava/lang/String;)V

    invoke-static {v2, v0, v13}, Lw0;->b(Ljava/lang/StringBuilder;Ljava/lang/String;Ljava/lang/String;)V

    .line 235
    throw v16

    :cond_3a
    move/from16 v22, v1

    move/from16 v24, v2

    move/from16 v17, v3

    .line 236
    iget-object v1, v0, Lx0;->B:Lp1;

    .line 237
    invoke-virtual {v11}, Lv0;->b()V

    const/4 v3, 0x0

    .line 238
    invoke-virtual {v11, v3}, Lv0;->d(Z)V

    .line 239
    iget-object v2, v11, Lv0;->d:Ll2;

    .line 240
    iget-object v3, v11, Lv0;->a:Lx0;

    .line 241
    iget-object v3, v3, Lx0;->w:Le6;

    .line 242
    iget v5, v3, Le6;->c:I

    if-lez v5, :cond_43

    .line 243
    iget v5, v3, Le6;->i:I

    const/4 v14, -0x2

    .line 244
    invoke-virtual {v2, v14}, Ll2;->a(I)I

    move-result v14

    if-eq v14, v5, :cond_43

    .line 245
    iget-boolean v14, v11, Lv0;->c:Z

    if-nez v14, :cond_3b

    iget-boolean v14, v11, Lv0;->e:Z

    if-eqz v14, :cond_3b

    const/4 v14, 0x0

    .line 246
    invoke-virtual {v11, v14}, Lv0;->d(Z)V

    .line 247
    iget-object v14, v11, Lv0;->b:Ln;

    .line 248
    iget-object v14, v14, Ln;->c:Lz4;

    .line 249
    sget-object v0, Lm4;->c:Lm4;

    invoke-virtual {v14, v0}, Lz4;->i(Lx4;)V

    const/4 v14, 0x1

    .line 250
    iput-boolean v14, v11, Lv0;->c:Z

    :cond_3b
    if-lez v5, :cond_43

    .line 251
    invoke-virtual {v3, v5}, Le6;->a(I)Le;

    move-result-object v0

    .line 252
    invoke-virtual {v2, v5}, Ll2;->c(I)V

    const/4 v3, 0x0

    .line 253
    invoke-virtual {v11, v3}, Lv0;->d(Z)V

    .line 254
    iget-object v2, v11, Lv0;->b:Ln;

    .line 255
    iget-object v2, v2, Ln;->c:Lz4;

    .line 256
    sget-object v5, Ll4;->c:Ll4;

    iget v14, v5, Lx4;->b:I

    .line 257
    invoke-virtual {v2, v5}, Lz4;->j(Lx4;)V

    .line 258
    invoke-static {v2, v3, v0}, Lk7;->g(Lz4;ILjava/lang/Object;)V

    .line 259
    iget v0, v2, Lz4;->i:I

    .line 260
    iget v3, v5, Lx4;->a:I

    move-object/from16 v18, v1

    .line 261
    invoke-static {v3}, Lz4;->e(I)I

    move-result v1

    if-ne v0, v1, :cond_3c

    .line 262
    iget v0, v2, Lz4;->j:I

    .line 263
    invoke-static {v14}, Lz4;->e(I)I

    move-result v1

    if-ne v0, v1, :cond_3c

    const/4 v0, 0x1

    .line 264
    iput-boolean v0, v11, Lv0;->c:Z

    goto :goto_28

    :cond_3c
    const/4 v0, 0x1

    .line 265
    new-instance v1, Ljava/lang/StringBuilder;

    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V

    const/4 v4, 0x0

    const/4 v11, 0x0

    :goto_26
    if-ge v4, v3, :cond_3f

    shl-int v15, v0, v4

    .line 266
    iget v0, v2, Lz4;->i:I

    and-int/2addr v15, v0

    if-eqz v15, :cond_3e

    if-lez v11, :cond_3d

    .line 267
    invoke-virtual {v1, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 268
    :cond_3d
    invoke-virtual {v5, v4}, Lx4;->b(I)Ljava/lang/String;

    move-result-object v0

    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    add-int/lit8 v11, v11, 0x1

    :cond_3e
    add-int/lit8 v4, v4, 0x1

    const/4 v0, 0x1

    goto :goto_26

    .line 269
    :cond_3f
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    .line 270
    new-instance v1, Ljava/lang/StringBuilder;

    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V

    const/4 v3, 0x0

    const/4 v4, 0x0

    :goto_27
    if-ge v3, v14, :cond_42

    const/16 v20, 0x1

    shl-int v15, v20, v3

    move/from16 v21, v14

    .line 271
    iget v14, v2, Lz4;->j:I

    and-int/2addr v15, v14

    if-eqz v15, :cond_41

    if-lez v11, :cond_40

    .line 272
    invoke-virtual {v1, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 273
    :cond_40
    invoke-virtual {v5, v3}, Ll4;->c(I)Ljava/lang/String;

    move-result-object v14

    invoke-virtual {v1, v14}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    add-int/lit8 v4, v4, 0x1

    :cond_41
    add-int/lit8 v3, v3, 0x1

    move/from16 v14, v21

    goto :goto_27

    .line 274
    :cond_42
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v1

    .line 275
    new-instance v2, Ljava/lang/StringBuilder;

    invoke-direct {v2, v7}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    invoke-virtual {v2, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    invoke-virtual {v2, v8}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v2, v11}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v2, v9}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 276
    invoke-static {v2, v0, v10, v4, v12}, Lw0;->c(Ljava/lang/StringBuilder;Ljava/lang/String;Ljava/lang/String;ILjava/lang/String;)V

    invoke-static {v2, v1, v13}, Lw0;->b(Ljava/lang/StringBuilder;Ljava/lang/String;Ljava/lang/String;)V

    .line 277
    throw v16

    :cond_43
    move-object/from16 v18, v1

    .line 278
    :goto_28
    invoke-virtual {v11}, Lv0;->c()V

    .line 279
    iget-object v0, v11, Lv0;->b:Ln;

    .line 280
    iget-object v0, v0, Ln;->c:Lz4;

    .line 281
    sget-object v1, Lo4;->c:Lo4;

    iget v2, v1, Lx4;->b:I

    .line 282
    invoke-virtual {v0, v1}, Lz4;->j(Lx4;)V

    const/4 v3, 0x0

    .line 283
    invoke-static {v0, v3, v4}, Lk7;->g(Lz4;ILjava/lang/Object;)V

    const/4 v14, 0x1

    .line 284
    invoke-static {v0, v14, v15}, Lk7;->g(Lz4;ILjava/lang/Object;)V

    move-object/from16 v3, v18

    move/from16 v4, v19

    .line 285
    invoke-static {v0, v4, v3}, Lk7;->g(Lz4;ILjava/lang/Object;)V

    .line 286
    iget v3, v0, Lz4;->i:I

    .line 287
    iget v4, v1, Lx4;->a:I

    .line 288
    invoke-static {v4}, Lz4;->e(I)I

    move-result v5

    if-ne v3, v5, :cond_45

    .line 289
    iget v3, v0, Lz4;->j:I

    .line 290
    invoke-static {v2}, Lz4;->e(I)I

    move-result v5

    if-ne v3, v5, :cond_45

    .line 291
    new-instance v0, Lp1;

    invoke-direct {v0}, Lp1;-><init>()V

    move-object/from16 v14, p0

    iput-object v0, v14, Lx0;->B:Lp1;

    goto/16 :goto_23

    .line 292
    :goto_29
    iput-boolean v3, v14, Lx0;->C:Z

    .line 293
    iget-object v0, v14, Lx0;->b:Lf6;

    .line 294
    iget v0, v0, Lf6;->b:I

    if-nez v0, :cond_44

    move/from16 v15, v24

    goto/16 :goto_35

    :cond_44
    move/from16 v5, v17

    .line 295
    invoke-virtual {v14, v5, v3}, Lx0;->G(II)V

    move/from16 v15, v24

    .line 296
    invoke-virtual {v14, v5, v15}, Lx0;->H(II)V

    goto/16 :goto_35

    .line 297
    :cond_45
    new-instance v3, Ljava/lang/StringBuilder;

    invoke-direct {v3}, Ljava/lang/StringBuilder;-><init>()V

    const/4 v5, 0x0

    const/4 v11, 0x0

    :goto_2a
    if-ge v5, v4, :cond_48

    const/16 v20, 0x1

    shl-int v14, v20, v5

    .line 298
    iget v15, v0, Lz4;->i:I

    and-int/2addr v14, v15

    if-eqz v14, :cond_47

    if-lez v11, :cond_46

    .line 299
    invoke-virtual {v3, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 300
    :cond_46
    invoke-virtual {v1, v5}, Lx4;->b(I)Ljava/lang/String;

    move-result-object v14

    invoke-virtual {v3, v14}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    add-int/lit8 v11, v11, 0x1

    :cond_47
    add-int/lit8 v5, v5, 0x1

    goto :goto_2a

    .line 301
    :cond_48
    invoke-virtual {v3}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v3

    .line 302
    new-instance v4, Ljava/lang/StringBuilder;

    invoke-direct {v4}, Ljava/lang/StringBuilder;-><init>()V

    const/4 v5, 0x0

    const/4 v14, 0x0

    :goto_2b
    if-ge v5, v2, :cond_4b

    const/16 v20, 0x1

    shl-int v15, v20, v5

    move/from16 v17, v2

    .line 303
    iget v2, v0, Lz4;->j:I

    and-int/2addr v15, v2

    if-eqz v15, :cond_4a

    if-lez v11, :cond_49

    .line 304
    invoke-virtual {v4, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 305
    :cond_49
    invoke-virtual {v1, v5}, Lo4;->c(I)Ljava/lang/String;

    move-result-object v2

    invoke-virtual {v4, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    add-int/lit8 v14, v14, 0x1

    :cond_4a
    add-int/lit8 v5, v5, 0x1

    move/from16 v2, v17

    goto :goto_2b

    .line 306
    :cond_4b
    invoke-virtual {v4}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    .line 307
    new-instance v2, Ljava/lang/StringBuilder;

    invoke-direct {v2, v7}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    invoke-virtual {v2, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    invoke-virtual {v2, v8}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v2, v11}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v2, v9}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 308
    invoke-static {v2, v3, v10, v14, v12}, Lw0;->c(Ljava/lang/StringBuilder;Ljava/lang/String;Ljava/lang/String;ILjava/lang/String;)V

    invoke-static {v2, v0, v13}, Lw0;->b(Ljava/lang/StringBuilder;Ljava/lang/String;Ljava/lang/String;)V

    .line 309
    throw v16

    .line 310
    :cond_4c
    const-string v0, "Unbalanced begin/end empty"

    .line 311
    invoke-static {v0}, Lf;->o(Ljava/lang/String;)V

    throw v16

    :cond_4d
    move-object v14, v0

    move/from16 v22, v1

    move v15, v2

    .line 312
    iget v0, v3, Le6;->m:I

    .line 313
    iget v1, v3, Le6;->l:I

    sub-int/2addr v0, v1

    if-lez v0, :cond_5f

    if-lez v0, :cond_5e

    const/4 v3, 0x0

    .line 314
    invoke-virtual {v11, v3}, Lv0;->d(Z)V

    .line 315
    iget-object v1, v11, Lv0;->d:Ll2;

    .line 316
    iget-object v2, v11, Lv0;->a:Lx0;

    .line 317
    iget-object v2, v2, Lx0;->w:Le6;

    .line 318
    iget v3, v2, Le6;->c:I

    if-lez v3, :cond_56

    .line 319
    iget v3, v2, Le6;->i:I

    const/4 v4, -0x2

    .line 320
    invoke-virtual {v1, v4}, Ll2;->a(I)I

    move-result v4

    if-eq v4, v3, :cond_56

    .line 321
    iget-boolean v4, v11, Lv0;->c:Z

    if-nez v4, :cond_4e

    iget-boolean v4, v11, Lv0;->e:Z

    if-eqz v4, :cond_4e

    const/4 v4, 0x0

    .line 322
    invoke-virtual {v11, v4}, Lv0;->d(Z)V

    .line 323
    iget-object v4, v11, Lv0;->b:Ln;

    .line 324
    iget-object v4, v4, Ln;->c:Lz4;

    .line 325
    sget-object v5, Lm4;->c:Lm4;

    invoke-virtual {v4, v5}, Lz4;->i(Lx4;)V

    const/4 v4, 0x1

    .line 326
    iput-boolean v4, v11, Lv0;->c:Z

    :cond_4e
    if-lez v3, :cond_56

    .line 327
    invoke-virtual {v2, v3}, Le6;->a(I)Le;

    move-result-object v2

    .line 328
    invoke-virtual {v1, v3}, Ll2;->c(I)V

    const/4 v3, 0x0

    .line 329
    invoke-virtual {v11, v3}, Lv0;->d(Z)V

    .line 330
    iget-object v1, v11, Lv0;->b:Ln;

    .line 331
    iget-object v1, v1, Ln;->c:Lz4;

    .line 332
    sget-object v4, Ll4;->c:Ll4;

    iget v5, v4, Lx4;->b:I

    .line 333
    invoke-virtual {v1, v4}, Lz4;->j(Lx4;)V

    .line 334
    invoke-static {v1, v3, v2}, Lk7;->g(Lz4;ILjava/lang/Object;)V

    .line 335
    iget v2, v1, Lz4;->i:I

    .line 336
    iget v3, v4, Lx4;->a:I

    move/from16 v24, v15

    .line 337
    invoke-static {v3}, Lz4;->e(I)I

    move-result v15

    if-ne v2, v15, :cond_4f

    .line 338
    iget v2, v1, Lz4;->j:I

    .line 339
    invoke-static {v5}, Lz4;->e(I)I

    move-result v15

    if-ne v2, v15, :cond_4f

    const/4 v2, 0x1

    .line 340
    iput-boolean v2, v11, Lv0;->c:Z

    goto :goto_2e

    :cond_4f
    const/4 v2, 0x1

    .line 341
    new-instance v0, Ljava/lang/StringBuilder;

    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V

    const/4 v11, 0x0

    const/4 v14, 0x0

    :goto_2c
    if-ge v11, v3, :cond_52

    shl-int v15, v2, v11

    .line 342
    iget v2, v1, Lz4;->i:I

    and-int/2addr v15, v2

    if-eqz v15, :cond_51

    if-lez v14, :cond_50

    .line 343
    invoke-virtual {v0, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 344
    :cond_50
    invoke-virtual {v4, v11}, Lx4;->b(I)Ljava/lang/String;

    move-result-object v2

    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    add-int/lit8 v14, v14, 0x1

    :cond_51
    add-int/lit8 v11, v11, 0x1

    const/4 v2, 0x1

    goto :goto_2c

    .line 345
    :cond_52
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    .line 346
    new-instance v2, Ljava/lang/StringBuilder;

    invoke-direct {v2}, Ljava/lang/StringBuilder;-><init>()V

    const/4 v3, 0x0

    const/4 v11, 0x0

    :goto_2d
    if-ge v3, v5, :cond_55

    const/16 v20, 0x1

    shl-int v15, v20, v3

    move/from16 v21, v5

    .line 347
    iget v5, v1, Lz4;->j:I

    and-int/2addr v15, v5

    if-eqz v15, :cond_54

    if-lez v14, :cond_53

    .line 348
    invoke-virtual {v2, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 349
    :cond_53
    invoke-virtual {v4, v3}, Ll4;->c(I)Ljava/lang/String;

    move-result-object v5

    invoke-virtual {v2, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    add-int/lit8 v11, v11, 0x1

    :cond_54
    add-int/lit8 v3, v3, 0x1

    move/from16 v5, v21

    goto :goto_2d

    .line 350
    :cond_55
    invoke-virtual {v2}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v1

    .line 351
    new-instance v2, Ljava/lang/StringBuilder;

    invoke-direct {v2, v7}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    invoke-virtual {v2, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    invoke-virtual {v2, v8}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v2, v14}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v2, v9}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 352
    invoke-static {v2, v0, v10, v11, v12}, Lw0;->c(Ljava/lang/StringBuilder;Ljava/lang/String;Ljava/lang/String;ILjava/lang/String;)V

    invoke-static {v2, v1, v13}, Lw0;->b(Ljava/lang/StringBuilder;Ljava/lang/String;Ljava/lang/String;)V

    .line 353
    throw v16

    :cond_56
    move/from16 v24, v15

    .line 354
    :goto_2e
    iget-object v1, v11, Lv0;->b:Ln;

    .line 355
    iget-object v1, v1, Ln;->c:Lz4;

    .line 356
    sget-object v2, Lt4;->c:Lt4;

    iget v3, v2, Lx4;->b:I

    .line 357
    invoke-virtual {v1, v2}, Lz4;->j(Lx4;)V

    const/4 v4, 0x0

    .line 358
    invoke-static {v1, v4, v0}, Lk7;->f(Lz4;II)V

    .line 359
    iget v0, v1, Lz4;->i:I

    .line 360
    iget v4, v2, Lx4;->a:I

    .line 361
    invoke-static {v4}, Lz4;->e(I)I

    move-result v5

    if-ne v0, v5, :cond_57

    .line 362
    iget v0, v1, Lz4;->j:I

    .line 363
    invoke-static {v3}, Lz4;->e(I)I

    move-result v5

    if-eq v0, v5, :cond_60

    .line 364
    :cond_57
    new-instance v0, Ljava/lang/StringBuilder;

    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V

    const/4 v5, 0x0

    const/4 v11, 0x0

    :goto_2f
    if-ge v5, v4, :cond_5a

    const/16 v20, 0x1

    shl-int v14, v20, v5

    .line 365
    iget v15, v1, Lz4;->i:I

    and-int/2addr v14, v15

    if-eqz v14, :cond_59

    if-lez v11, :cond_58

    .line 366
    invoke-virtual {v0, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 367
    :cond_58
    invoke-virtual {v2, v5}, Lt4;->b(I)Ljava/lang/String;

    move-result-object v14

    invoke-virtual {v0, v14}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    add-int/lit8 v11, v11, 0x1

    :cond_59
    add-int/lit8 v5, v5, 0x1

    goto :goto_2f

    .line 368
    :cond_5a
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    .line 369
    new-instance v4, Ljava/lang/StringBuilder;

    invoke-direct {v4}, Ljava/lang/StringBuilder;-><init>()V

    const/4 v5, 0x0

    const/4 v14, 0x0

    :goto_30
    if-ge v5, v3, :cond_5d

    const/16 v20, 0x1

    shl-int v15, v20, v5

    move/from16 v21, v3

    .line 370
    iget v3, v1, Lz4;->j:I

    and-int/2addr v15, v3

    if-eqz v15, :cond_5c

    if-lez v11, :cond_5b

    .line 371
    invoke-virtual {v4, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 372
    :cond_5b
    invoke-virtual {v2, v5}, Lx4;->c(I)Ljava/lang/String;

    move-result-object v3

    invoke-virtual {v4, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    add-int/lit8 v14, v14, 0x1

    :cond_5c
    add-int/lit8 v5, v5, 0x1

    move/from16 v3, v21

    goto :goto_30

    .line 373
    :cond_5d
    invoke-virtual {v4}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v1

    .line 374
    new-instance v3, Ljava/lang/StringBuilder;

    invoke-direct {v3, v7}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    invoke-virtual {v3, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    invoke-virtual {v3, v8}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v3, v11}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v3, v9}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 375
    invoke-static {v3, v0, v10, v14, v12}, Lw0;->c(Ljava/lang/StringBuilder;Ljava/lang/String;Ljava/lang/String;ILjava/lang/String;)V

    invoke-static {v3, v1, v13}, Lw0;->b(Ljava/lang/StringBuilder;Ljava/lang/String;Ljava/lang/String;)V

    .line 376
    throw v16

    :cond_5e
    move/from16 v24, v15

    .line 377
    invoke-virtual {v11}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    goto :goto_31

    :cond_5f
    move/from16 v24, v15

    .line 378
    :cond_60
    :goto_31
    iget-object v0, v11, Lv0;->a:Lx0;

    .line 379
    iget-object v0, v0, Lx0;->w:Le6;

    .line 380
    iget v0, v0, Le6;->i:I

    .line 381
    iget-object v1, v11, Lv0;->d:Ll2;

    move/from16 v2, v18

    invoke-virtual {v1, v2}, Ll2;->a(I)I

    move-result v3

    if-gt v3, v0, :cond_69

    .line 382
    invoke-virtual {v1, v2}, Ll2;->a(I)I

    move-result v2

    if-ne v2, v0, :cond_61

    const/4 v3, 0x0

    .line 383
    invoke-virtual {v11, v3}, Lv0;->d(Z)V

    .line 384
    invoke-virtual {v1}, Ll2;->b()I

    .line 385
    iget-object v0, v11, Lv0;->b:Ln;

    .line 386
    iget-object v0, v0, Ln;->c:Lz4;

    sget-object v1, Lk4;->c:Lk4;

    invoke-virtual {v0, v1}, Lz4;->i(Lx4;)V

    .line 387
    :cond_61
    iget-object v0, v14, Lx0;->w:Le6;

    .line 388
    iget v0, v0, Le6;->i:I

    .line 389
    invoke-virtual {v14, v0}, Lx0;->J(I)I

    move-result v1

    move/from16 v15, v24

    if-eq v15, v1, :cond_62

    .line 390
    invoke-virtual {v14, v0, v15}, Lx0;->H(II)V

    .line 391
    :cond_62
    iget-object v0, v14, Lx0;->w:Le6;

    .line 392
    iget v1, v0, Le6;->c:I

    .line 393
    iget-object v2, v0, Le6;->b:[I

    iget v3, v0, Le6;->k:I

    if-nez v3, :cond_67

    .line 394
    iget v3, v0, Le6;->g:I

    iget v4, v0, Le6;->h:I

    if-ne v3, v4, :cond_66

    .line 395
    iget v3, v0, Le6;->i:I

    mul-int/lit8 v3, v3, 0x5

    const/16 v19, 0x2

    add-int/lit8 v3, v3, 0x2

    .line 396
    aget v3, v2, v3

    .line 397
    iput v3, v0, Le6;->i:I

    if-gez v3, :cond_63

    move v4, v1

    goto :goto_32

    :cond_63
    mul-int/lit8 v4, v3, 0x5

    add-int/lit8 v4, v4, 0x3

    .line 398
    aget v4, v2, v4

    add-int/2addr v4, v3

    .line 399
    :goto_32
    iput v4, v0, Le6;->h:I

    .line 400
    iget-object v4, v0, Le6;->j:Ll2;

    .line 401
    invoke-virtual {v4}, Ll2;->b()I

    move-result v4

    if-gez v4, :cond_64

    const/4 v6, 0x0

    .line 402
    iput v6, v0, Le6;->l:I

    .line 403
    iput v6, v0, Le6;->m:I

    goto :goto_34

    .line 404
    :cond_64
    iput v4, v0, Le6;->l:I

    const/16 v20, 0x1

    add-int/lit8 v1, v1, -0x1

    if-lt v3, v1, :cond_65

    .line 405
    iget v1, v0, Le6;->e:I

    goto :goto_33

    :cond_65
    add-int/lit8 v3, v3, 0x1

    mul-int/lit8 v3, v3, 0x5

    add-int/lit8 v3, v3, 0x4

    .line 406
    aget v1, v2, v3

    .line 407
    :goto_33
    iput v1, v0, Le6;->m:I

    goto :goto_34

    .line 408
    :cond_66
    const-string v0, "endGroup() not called at the end of a group"

    .line 409
    invoke-static {v0}, Lm2;->b(Ljava/lang/String;)V

    throw v16

    .line 410
    :cond_67
    :goto_34
    invoke-virtual {v11}, Lv0;->c()V

    .line 411
    :goto_35
    iget-object v0, v14, Lx0;->e:Lm5;

    .line 412
    iget-object v0, v0, Lm5;->a:Ljava/util/ArrayList;

    .line 413
    invoke-virtual {v0}, Ljava/util/ArrayList;->size()I

    move-result v1

    const/16 v20, 0x1

    add-int/lit8 v1, v1, -0x1

    .line 414
    invoke-virtual {v0, v1}, Ljava/util/ArrayList;->remove(I)Ljava/lang/Object;

    move-result-object v0

    .line 415
    check-cast v0, Le5;

    if-eqz v0, :cond_68

    if-nez v22, :cond_68

    .line 416
    iget v1, v0, Le5;->c:I

    add-int/lit8 v1, v1, 0x1

    .line 417
    iput v1, v0, Le5;->c:I

    .line 418
    :cond_68
    iput-object v0, v14, Lx0;->f:Le5;

    .line 419
    invoke-virtual/range {v23 .. v23}, Ll2;->b()I

    move-result v0

    add-int/2addr v0, v15

    iput v0, v14, Lx0;->g:I

    .line 420
    invoke-virtual/range {v23 .. v23}, Ll2;->b()I

    move-result v0

    iput v0, v14, Lx0;->i:I

    .line 421
    invoke-virtual/range {v23 .. v23}, Ll2;->b()I

    move-result v0

    add-int/2addr v0, v15

    iput v0, v14, Lx0;->h:I

    return-void

    .line 422
    :cond_69
    const-string v0, "Missed recording an endGroup"

    .line 423
    invoke-static {v0}, Lm2;->b(Ljava/lang/String;)V

    throw v16

    :cond_6a
    move-object v14, v0

    move v15, v2

    .line 424
    invoke-virtual {v14}, Lx0;->s()V

    .line 425
    iget-object v0, v14, Lx0;->w:Le6;

    invoke-virtual {v0}, Le6;->i()I

    move-result v0

    .line 426
    invoke-virtual {v11, v1, v0}, Lv0;->e(II)V

    .line 427
    iget-object v0, v14, Lx0;->w:Le6;

    .line 428
    iget v0, v0, Le6;->g:I

    .line 429
    invoke-static {v7, v5, v0}, Lm2;->j(Ljava/util/ArrayList;II)V

    move-object v0, v14

    move v2, v15

    goto/16 :goto_1d

    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_2
        :pswitch_1
        :pswitch_1
        :pswitch_0
        :pswitch_1
        :pswitch_0
        :pswitch_0
    .end packed-switch

    :pswitch_data_1
    .packed-switch 0x0
        :pswitch_5
        :pswitch_4
        :pswitch_4
        :pswitch_3
        :pswitch_4
        :pswitch_3
        :pswitch_3
    .end packed-switch
.end method

.method public final k()Lo5;
    .registers 22

    .line 1
    move-object/from16 v0, p0

    .line 2
    .line 3
    iget-object v1, v0, Lx0;->u:Lm5;

    .line 4
    .line 5
    iget-object v2, v1, Lm5;->a:Ljava/util/ArrayList;

    .line 6
    .line 7
    invoke-virtual {v2}, Ljava/util/ArrayList;->isEmpty()Z

    .line 8
    .line 9
    .line 10
    move-result v2

    .line 11
    const/4 v3, 0x1

    .line 12
    if-nez v2, :cond_0

    .line 13
    .line 14
    iget-object v1, v1, Lm5;->a:Ljava/util/ArrayList;

    .line 15
    .line 16
    invoke-virtual {v1}, Ljava/util/ArrayList;->size()I

    .line 17
    .line 18
    .line 19
    move-result v2

    .line 20
    sub-int/2addr v2, v3

    .line 21
    invoke-virtual {v1, v2}, Ljava/util/ArrayList;->remove(I)Ljava/lang/Object;

    .line 22
    .line 23
    .line 24
    move-result-object v1

    .line 25
    check-cast v1, Lo5;

    .line 26
    .line 27
    goto :goto_0

    .line 28
    :cond_0
    const/4 v1, 0x0

    .line 29
    :goto_0
    if-nez v1, :cond_1

    .line 30
    .line 31
    const/16 v16, 0x0

    .line 32
    .line 33
    goto/16 :goto_8

    .line 34
    .line 35
    :cond_1
    iget v2, v1, Lo5;->a:I

    .line 36
    .line 37
    and-int/lit8 v5, v2, -0x9

    .line 38
    .line 39
    iput v5, v1, Lo5;->a:I

    .line 40
    .line 41
    iget v5, v0, Lx0;->r:I

    .line 42
    .line 43
    iget-object v6, v1, Lo5;->f:Lq3;

    .line 44
    .line 45
    const/4 v7, 0x0

    .line 46
    if-eqz v6, :cond_6

    .line 47
    .line 48
    and-int/lit8 v2, v2, 0x10

    .line 49
    .line 50
    if-nez v2, :cond_6

    .line 51
    .line 52
    iget-object v2, v6, Lq3;->b:[Ljava/lang/Object;

    .line 53
    .line 54
    iget-object v8, v6, Lq3;->c:[I

    .line 55
    .line 56
    iget-object v9, v6, Lq3;->a:[J

    .line 57
    .line 58
    array-length v10, v9

    .line 59
    add-int/lit8 v10, v10, -0x2

    .line 60
    .line 61
    if-ltz v10, :cond_6

    .line 62
    .line 63
    move v11, v7

    .line 64
    :goto_1
    aget-wide v12, v9, v11

    .line 65
    .line 66
    not-long v14, v12

    .line 67
    const/16 v16, 0x7

    .line 68
    .line 69
    shl-long v14, v14, v16

    .line 70
    .line 71
    and-long/2addr v14, v12

    .line 72
    const-wide v16, -0x7f7f7f7f7f7f7f80L    # -2.937446524422997E-306

    .line 73
    .line 74
    .line 75
    .line 76
    .line 77
    and-long v14, v14, v16

    .line 78
    .line 79
    cmp-long v14, v14, v16

    .line 80
    .line 81
    if-eqz v14, :cond_4

    .line 82
    .line 83
    sub-int v14, v11, v10

    .line 84
    .line 85
    not-int v14, v14

    .line 86
    ushr-int/lit8 v14, v14, 0x1f

    .line 87
    .line 88
    const/16 v15, 0x8

    .line 89
    .line 90
    rsub-int/lit8 v14, v14, 0x8

    .line 91
    .line 92
    move v4, v7

    .line 93
    const/16 v16, 0x0

    .line 94
    .line 95
    :goto_2
    if-ge v4, v14, :cond_3

    .line 96
    .line 97
    const-wide/16 v17, 0xff

    .line 98
    .line 99
    and-long v17, v12, v17

    .line 100
    .line 101
    const-wide/16 v19, 0x80

    .line 102
    .line 103
    cmp-long v17, v17, v19

    .line 104
    .line 105
    if-gez v17, :cond_2

    .line 106
    .line 107
    shl-int/lit8 v17, v11, 0x3

    .line 108
    .line 109
    add-int v17, v17, v4

    .line 110
    .line 111
    aget-object v18, v2, v17

    .line 112
    .line 113
    aget v3, v8, v17

    .line 114
    .line 115
    if-eq v3, v5, :cond_2

    .line 116
    .line 117
    new-instance v2, Ln5;

    .line 118
    .line 119
    invoke-direct {v2, v1, v5, v6}, Ln5;-><init>(Lo5;ILq3;)V

    .line 120
    .line 121
    .line 122
    goto :goto_5

    .line 123
    :cond_2
    shr-long/2addr v12, v15

    .line 124
    add-int/lit8 v4, v4, 0x1

    .line 125
    .line 126
    goto :goto_2

    .line 127
    :cond_3
    if-ne v14, v15, :cond_5

    .line 128
    .line 129
    goto :goto_3

    .line 130
    :cond_4
    const/16 v16, 0x0

    .line 131
    .line 132
    :goto_3
    if-eq v11, v10, :cond_5

    .line 133
    .line 134
    add-int/lit8 v11, v11, 0x1

    .line 135
    .line 136
    goto :goto_1

    .line 137
    :cond_5
    :goto_4
    move-object/from16 v2, v16

    .line 138
    .line 139
    goto :goto_5

    .line 140
    :cond_6
    const/16 v16, 0x0

    .line 141
    .line 142
    goto :goto_4

    .line 143
    :goto_5
    if-eqz v2, :cond_e

    .line 144
    .line 145
    iget-object v3, v0, Lx0;->z:Lv0;

    .line 146
    .line 147
    iget-object v3, v3, Lv0;->b:Ln;

    .line 148
    .line 149
    iget-object v3, v3, Ln;->c:Lz4;

    .line 150
    .line 151
    sget-object v4, Lj4;->c:Lj4;

    .line 152
    .line 153
    iget v5, v4, Lx4;->b:I

    .line 154
    .line 155
    invoke-virtual {v3, v4}, Lz4;->j(Lx4;)V

    .line 156
    .line 157
    .line 158
    invoke-static {v3, v7, v2}, Lk7;->g(Lz4;ILjava/lang/Object;)V

    .line 159
    .line 160
    .line 161
    iget-object v2, v0, Lx0;->d:Lb1;

    .line 162
    .line 163
    const/4 v6, 0x1

    .line 164
    invoke-static {v3, v6, v2}, Lk7;->g(Lz4;ILjava/lang/Object;)V

    .line 165
    .line 166
    .line 167
    iget v2, v3, Lz4;->i:I

    .line 168
    .line 169
    iget v6, v4, Lx4;->a:I

    .line 170
    .line 171
    invoke-static {v6}, Lz4;->e(I)I

    .line 172
    .line 173
    .line 174
    move-result v8

    .line 175
    if-ne v2, v8, :cond_7

    .line 176
    .line 177
    iget v2, v3, Lz4;->j:I

    .line 178
    .line 179
    invoke-static {v5}, Lz4;->e(I)I

    .line 180
    .line 181
    .line 182
    move-result v8

    .line 183
    if-eq v2, v8, :cond_e

    .line 184
    .line 185
    :cond_7
    new-instance v0, Ljava/lang/StringBuilder;

    .line 186
    .line 187
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V

    .line 188
    .line 189
    .line 190
    move v1, v7

    .line 191
    move v2, v1

    .line 192
    :goto_6
    const-string v8, ", "

    .line 193
    .line 194
    if-ge v1, v6, :cond_a

    .line 195
    .line 196
    const/16 v18, 0x1

    .line 197
    .line 198
    shl-int v9, v18, v1

    .line 199
    .line 200
    iget v10, v3, Lz4;->i:I

    .line 201
    .line 202
    and-int/2addr v9, v10

    .line 203
    if-eqz v9, :cond_9

    .line 204
    .line 205
    if-lez v2, :cond_8

    .line 206
    .line 207
    invoke-virtual {v0, v8}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 208
    .line 209
    .line 210
    :cond_8
    invoke-virtual {v4, v1}, Lx4;->b(I)Ljava/lang/String;

    .line 211
    .line 212
    .line 213
    move-result-object v8

    .line 214
    invoke-virtual {v0, v8}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 215
    .line 216
    .line 217
    add-int/lit8 v2, v2, 0x1

    .line 218
    .line 219
    :cond_9
    add-int/lit8 v1, v1, 0x1

    .line 220
    .line 221
    goto :goto_6

    .line 222
    :cond_a
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 223
    .line 224
    .line 225
    move-result-object v0

    .line 226
    new-instance v1, Ljava/lang/StringBuilder;

    .line 227
    .line 228
    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V

    .line 229
    .line 230
    .line 231
    move v6, v7

    .line 232
    :goto_7
    if-ge v7, v5, :cond_d

    .line 233
    .line 234
    const/16 v18, 0x1

    .line 235
    .line 236
    shl-int v9, v18, v7

    .line 237
    .line 238
    iget v10, v3, Lz4;->j:I

    .line 239
    .line 240
    and-int/2addr v9, v10

    .line 241
    if-eqz v9, :cond_c

    .line 242
    .line 243
    if-lez v2, :cond_b

    .line 244
    .line 245
    invoke-virtual {v1, v8}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 246
    .line 247
    .line 248
    :cond_b
    invoke-virtual {v4, v7}, Lj4;->c(I)Ljava/lang/String;

    .line 249
    .line 250
    .line 251
    move-result-object v9

    .line 252
    invoke-virtual {v1, v9}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 253
    .line 254
    .line 255
    add-int/lit8 v6, v6, 0x1

    .line 256
    .line 257
    :cond_c
    add-int/lit8 v7, v7, 0x1

    .line 258
    .line 259
    goto :goto_7

    .line 260
    :cond_d
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 261
    .line 262
    .line 263
    move-result-object v1

    .line 264
    new-instance v3, Ljava/lang/StringBuilder;

    .line 265
    .line 266
    const-string v5, "Error while pushing "

    .line 267
    .line 268
    invoke-direct {v3, v5}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 269
    .line 270
    .line 271
    invoke-virtual {v3, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 272
    .line 273
    .line 274
    const-string v4, ". Not all arguments were provided. Missing "

    .line 275
    .line 276
    invoke-virtual {v3, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 277
    .line 278
    .line 279
    invoke-virtual {v3, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 280
    .line 281
    .line 282
    const-string v2, " int arguments ("

    .line 283
    .line 284
    invoke-virtual {v3, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 285
    .line 286
    .line 287
    const-string v2, ") and "

    .line 288
    .line 289
    const-string v4, " object arguments ("

    .line 290
    .line 291
    invoke-static {v3, v0, v2, v6, v4}, Lw0;->c(Ljava/lang/StringBuilder;Ljava/lang/String;Ljava/lang/String;ILjava/lang/String;)V

    .line 292
    .line 293
    .line 294
    const-string v0, ")."

    .line 295
    .line 296
    invoke-static {v3, v1, v0}, Lw0;->b(Ljava/lang/StringBuilder;Ljava/lang/String;Ljava/lang/String;)V

    .line 297
    .line 298
    .line 299
    throw v16

    .line 300
    :cond_e
    :goto_8
    if-eqz v1, :cond_11

    .line 301
    .line 302
    iget v2, v1, Lo5;->a:I

    .line 303
    .line 304
    and-int/lit8 v3, v2, 0x10

    .line 305
    .line 306
    if-nez v3, :cond_11

    .line 307
    .line 308
    const/16 v18, 0x1

    .line 309
    .line 310
    and-int/lit8 v2, v2, 0x1

    .line 311
    .line 312
    if-eqz v2, :cond_11

    .line 313
    .line 314
    iget-object v2, v1, Lo5;->c:Le;

    .line 315
    .line 316
    if-nez v2, :cond_10

    .line 317
    .line 318
    iget-boolean v2, v0, Lx0;->C:Z

    .line 319
    .line 320
    if-eqz v2, :cond_f

    .line 321
    .line 322
    iget-object v2, v0, Lx0;->y:Lh6;

    .line 323
    .line 324
    iget v3, v2, Lh6;->v:I

    .line 325
    .line 326
    invoke-virtual {v2, v3}, Lh6;->b(I)Le;

    .line 327
    .line 328
    .line 329
    move-result-object v2

    .line 330
    goto :goto_9

    .line 331
    :cond_f
    iget-object v2, v0, Lx0;->w:Le6;

    .line 332
    .line 333
    iget v3, v2, Le6;->i:I

    .line 334
    .line 335
    invoke-virtual {v2, v3}, Le6;->a(I)Le;

    .line 336
    .line 337
    .line 338
    move-result-object v2

    .line 339
    :goto_9
    iput-object v2, v1, Lo5;->c:Le;

    .line 340
    .line 341
    :cond_10
    iget v2, v1, Lo5;->a:I

    .line 342
    .line 343
    and-int/lit8 v2, v2, -0x5

    .line 344
    .line 345
    iput v2, v1, Lo5;->a:I

    .line 346
    .line 347
    move-object v4, v1

    .line 348
    goto :goto_a

    .line 349
    :cond_11
    move-object/from16 v4, v16

    .line 350
    .line 351
    :goto_a
    invoke-virtual {v0}, Lx0;->j()V

    .line 352
    .line 353
    .line 354
    return-object v4
.end method

.method public final l()V
    .registers 5

    .line 1
    invoke-virtual {p0}, Lx0;->j()V

    .line 2
    .line 3
    .line 4
    invoke-virtual {p0}, Lx0;->j()V

    .line 5
    .line 6
    .line 7
    iget-object v0, p0, Lx0;->z:Lv0;

    .line 8
    .line 9
    iget-boolean v1, v0, Lv0;->c:Z

    .line 10
    .line 11
    const/4 v2, 0x0

    .line 12
    if-eqz v1, :cond_0

    .line 13
    .line 14
    invoke-virtual {v0, v2}, Lv0;->d(Z)V

    .line 15
    .line 16
    .line 17
    invoke-virtual {v0, v2}, Lv0;->d(Z)V

    .line 18
    .line 19
    .line 20
    iget-object v1, v0, Lv0;->b:Ln;

    .line 21
    .line 22
    iget-object v1, v1, Ln;->c:Lz4;

    .line 23
    .line 24
    sget-object v3, Lk4;->c:Lk4;

    .line 25
    .line 26
    invoke-virtual {v1, v3}, Lz4;->i(Lx4;)V

    .line 27
    .line 28
    .line 29
    iput-boolean v2, v0, Lv0;->c:Z

    .line 30
    .line 31
    :cond_0
    invoke-virtual {v0}, Lv0;->b()V

    .line 32
    .line 33
    .line 34
    iget-object v0, v0, Lv0;->d:Ll2;

    .line 35
    .line 36
    iget v0, v0, Ll2;->b:I

    .line 37
    .line 38
    const/4 v1, 0x0

    .line 39
    if-nez v0, :cond_3

    .line 40
    .line 41
    iget-object v0, p0, Lx0;->e:Lm5;

    .line 42
    .line 43
    iget-object v0, v0, Lm5;->a:Ljava/util/ArrayList;

    .line 44
    .line 45
    invoke-virtual {v0}, Ljava/util/ArrayList;->isEmpty()Z

    .line 46
    .line 47
    .line 48
    move-result v0

    .line 49
    if-eqz v0, :cond_2

    .line 50
    .line 51
    invoke-virtual {p0}, Lx0;->e()V

    .line 52
    .line 53
    .line 54
    iget-object v0, p0, Lx0;->w:Le6;

    .line 55
    .line 56
    invoke-virtual {v0}, Le6;->c()V

    .line 57
    .line 58
    .line 59
    iget-object v0, p0, Lx0;->q:Ll2;

    .line 60
    .line 61
    invoke-virtual {v0}, Ll2;->b()I

    .line 62
    .line 63
    .line 64
    move-result v0

    .line 65
    if-eqz v0, :cond_1

    .line 66
    .line 67
    const/4 v2, 0x1

    .line 68
    :cond_1
    iput-boolean v2, p0, Lx0;->p:Z

    .line 69
    .line 70
    return-void

    .line 71
    :cond_2
    const-string p0, "Start/end imbalance"

    .line 72
    .line 73
    invoke-static {p0}, Lm2;->b(Ljava/lang/String;)V

    .line 74
    .line 75
    .line 76
    throw v1

    .line 77
    :cond_3
    const-string p0, "Missed recording an endGroup()"

    .line 78
    .line 79
    invoke-static {p0}, Lm2;->b(Ljava/lang/String;)V

    .line 80
    .line 81
    .line 82
    throw v1
.end method

.method public final m(ZLe5;)V
    .registers 5

    .line 1
    iget-object v0, p0, Lx0;->f:Le5;

    .line 2
    .line 3
    iget-object v1, p0, Lx0;->e:Lm5;

    .line 4
    .line 5
    iget-object v1, v1, Lm5;->a:Ljava/util/ArrayList;

    .line 6
    .line 7
    invoke-virtual {v1, v0}, Ljava/util/ArrayList;->add(Ljava/lang/Object;)Z

    .line 8
    .line 9
    .line 10
    iput-object p2, p0, Lx0;->f:Le5;

    .line 11
    .line 12
    iget p2, p0, Lx0;->h:I

    .line 13
    .line 14
    iget-object v0, p0, Lx0;->j:Ll2;

    .line 15
    .line 16
    invoke-virtual {v0, p2}, Ll2;->c(I)V

    .line 17
    .line 18
    .line 19
    iget p2, p0, Lx0;->i:I

    .line 20
    .line 21
    invoke-virtual {v0, p2}, Ll2;->c(I)V

    .line 22
    .line 23
    .line 24
    iget p2, p0, Lx0;->g:I

    .line 25
    .line 26
    invoke-virtual {v0, p2}, Ll2;->c(I)V

    .line 27
    .line 28
    .line 29
    const/4 p2, 0x0

    .line 30
    if-eqz p1, :cond_0

    .line 31
    .line 32
    iput p2, p0, Lx0;->g:I

    .line 33
    .line 34
    :cond_0
    iput p2, p0, Lx0;->h:I

    .line 35
    .line 36
    iput p2, p0, Lx0;->i:I

    .line 37
    .line 38
    return-void
.end method

.method public final n()V
    .registers 3

    .line 1
    new-instance v0, Lf6;

    .line 2
    .line 3
    invoke-direct {v0}, Lf6;-><init>()V

    .line 4
    .line 5
    .line 6
    iget-boolean v1, p0, Lx0;->s:Z

    .line 7
    .line 8
    if-eqz v1, :cond_0

    .line 9
    .line 10
    new-instance v1, Ljava/util/HashMap;

    .line 11
    .line 12
    invoke-direct {v1}, Ljava/util/HashMap;-><init>()V

    .line 13
    .line 14
    .line 15
    iput-object v1, v0, Lf6;->i:Ljava/util/HashMap;

    .line 16
    .line 17
    :cond_0
    sget-object v1, Ls5;->n:Ljava/util/concurrent/atomic/AtomicReference;

    .line 18
    .line 19
    invoke-virtual {v1}, Ljava/util/concurrent/atomic/AtomicReference;->get()Ljava/lang/Object;

    .line 20
    .line 21
    .line 22
    move-result-object v1

    .line 23
    check-cast v1, Ljava/lang/Boolean;

    .line 24
    .line 25
    invoke-virtual {v1}, Ljava/lang/Boolean;->booleanValue()Z

    .line 26
    .line 27
    .line 28
    move-result v1

    .line 29
    if-eqz v1, :cond_1

    .line 30
    .line 31
    new-instance v1, Lo3;

    .line 32
    .line 33
    invoke-direct {v1}, Lo3;-><init>()V

    .line 34
    .line 35
    .line 36
    iput-object v1, v0, Lf6;->j:Lo3;

    .line 37
    .line 38
    :cond_1
    iput-object v0, p0, Lx0;->x:Lf6;

    .line 39
    .line 40
    invoke-virtual {v0}, Lf6;->c()Lh6;

    .line 41
    .line 42
    .line 43
    move-result-object v0

    .line 44
    const/4 v1, 0x1

    .line 45
    invoke-virtual {v0, v1}, Lh6;->e(Z)V

    .line 46
    .line 47
    .line 48
    iput-object v0, p0, Lx0;->y:Lh6;

    .line 49
    .line 50
    return-void
.end method

.method public final o()Lo5;
    .registers 2

    .line 1
    iget-object p0, p0, Lx0;->u:Lm5;

    .line 2
    .line 3
    iget-object v0, p0, Lm5;->a:Ljava/util/ArrayList;

    .line 4
    .line 5
    invoke-virtual {v0}, Ljava/util/ArrayList;->isEmpty()Z

    .line 6
    .line 7
    .line 8
    move-result v0

    .line 9
    if-nez v0, :cond_0

    .line 10
    .line 11
    iget-object p0, p0, Lm5;->a:Ljava/util/ArrayList;

    .line 12
    .line 13
    invoke-virtual {p0}, Ljava/util/ArrayList;->size()I

    .line 14
    .line 15
    .line 16
    move-result v0

    .line 17
    add-int/lit8 v0, v0, -0x1

    .line 18
    .line 19
    invoke-virtual {p0, v0}, Ljava/util/ArrayList;->get(I)Ljava/lang/Object;

    .line 20
    .line 21
    .line 22
    move-result-object p0

    .line 23
    check-cast p0, Lo5;

    .line 24
    .line 25
    return-object p0

    .line 26
    :cond_0
    const/4 p0, 0x0

    .line 27
    return-object p0
.end method

.method public final p()Z
    .registers 2

    .line 1
    iget-boolean v0, p0, Lx0;->C:Z

    .line 2
    .line 3
    if-nez v0, :cond_0

    .line 4
    .line 5
    iget-boolean v0, p0, Lx0;->p:Z

    .line 6
    .line 7
    if-nez v0, :cond_0

    .line 8
    .line 9
    invoke-virtual {p0}, Lx0;->o()Lo5;

    .line 10
    .line 11
    .line 12
    move-result-object p0

    .line 13
    if-eqz p0, :cond_0

    .line 14
    .line 15
    iget p0, p0, Lo5;->a:I

    .line 16
    .line 17
    and-int/lit8 p0, p0, 0x8

    .line 18
    .line 19
    if-nez p0, :cond_0

    .line 20
    .line 21
    const/4 p0, 0x1

    .line 22
    return p0

    .line 23
    :cond_0
    const/4 p0, 0x0

    .line 24
    return p0
.end method

.method public final q()Ljava/lang/Object;
    .registers 2

    .line 1
    iget-boolean v0, p0, Lx0;->C:Z

    .line 2
    .line 3
    if-eqz v0, :cond_0

    .line 4
    .line 5
    sget-object p0, Lt0;->a:Ld1;

    .line 6
    .line 7
    return-object p0

    .line 8
    :cond_0
    iget-object p0, p0, Lx0;->w:Le6;

    .line 9
    .line 10
    invoke-virtual {p0}, Le6;->e()Ljava/lang/Object;

    .line 11
    .line 12
    .line 13
    move-result-object p0

    .line 14
    return-object p0
.end method

.method public final r(I)I
    .registers 6

    .line 1
    iget-object v0, p0, Lx0;->w:Le6;

    .line 2
    .line 3
    iget-object v0, v0, Le6;->b:[I

    .line 4
    .line 5
    mul-int/lit8 v1, p1, 0x5

    .line 6
    .line 7
    add-int/lit8 v1, v1, 0x2

    .line 8
    .line 9
    aget v0, v0, v1

    .line 10
    .line 11
    add-int/lit8 v0, v0, 0x1

    .line 12
    .line 13
    const/4 v1, 0x0

    .line 14
    :goto_0
    if-ge v0, p1, :cond_1

    .line 15
    .line 16
    iget-object v2, p0, Lx0;->w:Le6;

    .line 17
    .line 18
    iget-object v2, v2, Le6;->b:[I

    .line 19
    .line 20
    invoke-static {v2, v0}, Lf;->g([II)Z

    .line 21
    .line 22
    .line 23
    move-result v2

    .line 24
    if-nez v2, :cond_0

    .line 25
    .line 26
    add-int/lit8 v1, v1, 0x1

    .line 27
    .line 28
    :cond_0
    iget-object v2, p0, Lx0;->w:Le6;

    .line 29
    .line 30
    iget-object v2, v2, Le6;->b:[I

    .line 31
    .line 32
    mul-int/lit8 v3, v0, 0x5

    .line 33
    .line 34
    add-int/lit8 v3, v3, 0x3

    .line 35
    .line 36
    aget v2, v2, v3

    .line 37
    .line 38
    add-int/2addr v0, v2

    .line 39
    goto :goto_0

    .line 40
    :cond_1
    return v1
.end method

.method public final s()V
    .registers 12

    .line 1
    iget-object v0, p0, Lx0;->w:Le6;

    .line 2
    .line 3
    iget v0, v0, Le6;->g:I

    .line 4
    .line 5
    const/4 v1, 0x0

    .line 6
    invoke-static {p0, v0, v1, v1}, Lx0;->v(Lx0;IZI)I

    .line 7
    .line 8
    .line 9
    iget-object p0, p0, Lx0;->z:Lv0;

    .line 10
    .line 11
    invoke-virtual {p0}, Lv0;->c()V

    .line 12
    .line 13
    .line 14
    invoke-virtual {p0, v1}, Lv0;->d(Z)V

    .line 15
    .line 16
    .line 17
    iget-object v0, p0, Lv0;->d:Ll2;

    .line 18
    .line 19
    iget-object v2, p0, Lv0;->a:Lx0;

    .line 20
    .line 21
    iget-object v3, v2, Lx0;->w:Le6;

    .line 22
    .line 23
    iget v4, v3, Le6;->c:I

    .line 24
    .line 25
    if-lez v4, :cond_8

    .line 26
    .line 27
    iget v4, v3, Le6;->i:I

    .line 28
    .line 29
    const/4 v5, -0x2

    .line 30
    invoke-virtual {v0, v5}, Ll2;->a(I)I

    .line 31
    .line 32
    .line 33
    move-result v5

    .line 34
    if-eq v5, v4, :cond_8

    .line 35
    .line 36
    iget-boolean v5, p0, Lv0;->c:Z

    .line 37
    .line 38
    const/4 v6, 0x1

    .line 39
    if-nez v5, :cond_0

    .line 40
    .line 41
    iget-boolean v5, p0, Lv0;->e:Z

    .line 42
    .line 43
    if-eqz v5, :cond_0

    .line 44
    .line 45
    invoke-virtual {p0, v1}, Lv0;->d(Z)V

    .line 46
    .line 47
    .line 48
    iget-object v5, p0, Lv0;->b:Ln;

    .line 49
    .line 50
    iget-object v5, v5, Ln;->c:Lz4;

    .line 51
    .line 52
    sget-object v7, Lm4;->c:Lm4;

    .line 53
    .line 54
    invoke-virtual {v5, v7}, Lz4;->i(Lx4;)V

    .line 55
    .line 56
    .line 57
    iput-boolean v6, p0, Lv0;->c:Z

    .line 58
    .line 59
    :cond_0
    if-lez v4, :cond_8

    .line 60
    .line 61
    invoke-virtual {v3, v4}, Le6;->a(I)Le;

    .line 62
    .line 63
    .line 64
    move-result-object v3

    .line 65
    invoke-virtual {v0, v4}, Ll2;->c(I)V

    .line 66
    .line 67
    .line 68
    invoke-virtual {p0, v1}, Lv0;->d(Z)V

    .line 69
    .line 70
    .line 71
    iget-object v0, p0, Lv0;->b:Ln;

    .line 72
    .line 73
    iget-object v0, v0, Ln;->c:Lz4;

    .line 74
    .line 75
    sget-object v4, Ll4;->c:Ll4;

    .line 76
    .line 77
    iget v5, v4, Lx4;->b:I

    .line 78
    .line 79
    invoke-virtual {v0, v4}, Lz4;->j(Lx4;)V

    .line 80
    .line 81
    .line 82
    invoke-static {v0, v1, v3}, Lk7;->g(Lz4;ILjava/lang/Object;)V

    .line 83
    .line 84
    .line 85
    iget v3, v0, Lz4;->i:I

    .line 86
    .line 87
    iget v7, v4, Lx4;->a:I

    .line 88
    .line 89
    invoke-static {v7}, Lz4;->e(I)I

    .line 90
    .line 91
    .line 92
    move-result v8

    .line 93
    if-ne v3, v8, :cond_1

    .line 94
    .line 95
    iget v3, v0, Lz4;->j:I

    .line 96
    .line 97
    invoke-static {v5}, Lz4;->e(I)I

    .line 98
    .line 99
    .line 100
    move-result v8

    .line 101
    if-ne v3, v8, :cond_1

    .line 102
    .line 103
    iput-boolean v6, p0, Lv0;->c:Z

    .line 104
    .line 105
    goto/16 :goto_2

    .line 106
    .line 107
    :cond_1
    new-instance p0, Ljava/lang/StringBuilder;

    .line 108
    .line 109
    invoke-direct {p0}, Ljava/lang/StringBuilder;-><init>()V

    .line 110
    .line 111
    .line 112
    move v2, v1

    .line 113
    move v3, v2

    .line 114
    :goto_0
    const-string v8, ", "

    .line 115
    .line 116
    if-ge v2, v7, :cond_4

    .line 117
    .line 118
    shl-int v9, v6, v2

    .line 119
    .line 120
    iget v10, v0, Lz4;->i:I

    .line 121
    .line 122
    and-int/2addr v9, v10

    .line 123
    if-eqz v9, :cond_3

    .line 124
    .line 125
    if-lez v3, :cond_2

    .line 126
    .line 127
    invoke-virtual {p0, v8}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 128
    .line 129
    .line 130
    :cond_2
    invoke-virtual {v4, v2}, Lx4;->b(I)Ljava/lang/String;

    .line 131
    .line 132
    .line 133
    move-result-object v8

    .line 134
    invoke-virtual {p0, v8}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 135
    .line 136
    .line 137
    add-int/lit8 v3, v3, 0x1

    .line 138
    .line 139
    :cond_3
    add-int/lit8 v2, v2, 0x1

    .line 140
    .line 141
    goto :goto_0

    .line 142
    :cond_4
    invoke-virtual {p0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 143
    .line 144
    .line 145
    move-result-object p0

    .line 146
    new-instance v2, Ljava/lang/StringBuilder;

    .line 147
    .line 148
    invoke-direct {v2}, Ljava/lang/StringBuilder;-><init>()V

    .line 149
    .line 150
    .line 151
    move v7, v1

    .line 152
    :goto_1
    if-ge v1, v5, :cond_7

    .line 153
    .line 154
    shl-int v9, v6, v1

    .line 155
    .line 156
    iget v10, v0, Lz4;->j:I

    .line 157
    .line 158
    and-int/2addr v9, v10

    .line 159
    if-eqz v9, :cond_6

    .line 160
    .line 161
    if-lez v3, :cond_5

    .line 162
    .line 163
    invoke-virtual {v2, v8}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 164
    .line 165
    .line 166
    :cond_5
    invoke-virtual {v4, v1}, Ll4;->c(I)Ljava/lang/String;

    .line 167
    .line 168
    .line 169
    move-result-object v9

    .line 170
    invoke-virtual {v2, v9}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 171
    .line 172
    .line 173
    add-int/lit8 v7, v7, 0x1

    .line 174
    .line 175
    :cond_6
    add-int/lit8 v1, v1, 0x1

    .line 176
    .line 177
    goto :goto_1

    .line 178
    :cond_7
    invoke-virtual {v2}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 179
    .line 180
    .line 181
    move-result-object v0

    .line 182
    new-instance v1, Ljava/lang/StringBuilder;

    .line 183
    .line 184
    const-string v2, "Error while pushing "

    .line 185
    .line 186
    invoke-direct {v1, v2}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 187
    .line 188
    .line 189
    invoke-virtual {v1, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 190
    .line 191
    .line 192
    const-string v2, ". Not all arguments were provided. Missing "

    .line 193
    .line 194
    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 195
    .line 196
    .line 197
    invoke-virtual {v1, v3}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 198
    .line 199
    .line 200
    const-string v2, " int arguments ("

    .line 201
    .line 202
    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 203
    .line 204
    .line 205
    const-string v2, ") and "

    .line 206
    .line 207
    const-string v3, " object arguments ("

    .line 208
    .line 209
    invoke-static {v1, p0, v2, v7, v3}, Lw0;->c(Ljava/lang/StringBuilder;Ljava/lang/String;Ljava/lang/String;ILjava/lang/String;)V

    .line 210
    .line 211
    .line 212
    const-string p0, ")."

    .line 213
    .line 214
    invoke-static {v1, v0, p0}, Lw0;->b(Ljava/lang/StringBuilder;Ljava/lang/String;Ljava/lang/String;)V

    .line 215
    .line 216
    .line 217
    const/4 p0, 0x0

    .line 218
    throw p0

    .line 219
    :cond_8
    :goto_2
    iget-object v0, p0, Lv0;->b:Ln;

    .line 220
    .line 221
    iget-object v0, v0, Ln;->c:Lz4;

    .line 222
    .line 223
    sget-object v1, Lr4;->c:Lr4;

    .line 224
    .line 225
    invoke-virtual {v0, v1}, Lz4;->i(Lx4;)V

    .line 226
    .line 227
    .line 228
    iget v0, p0, Lv0;->f:I

    .line 229
    .line 230
    iget-object v1, v2, Lx0;->w:Le6;

    .line 231
    .line 232
    iget-object v2, v1, Le6;->b:[I

    .line 233
    .line 234
    iget v1, v1, Le6;->g:I

    .line 235
    .line 236
    mul-int/lit8 v1, v1, 0x5

    .line 237
    .line 238
    add-int/lit8 v1, v1, 0x3

    .line 239
    .line 240
    aget v1, v2, v1

    .line 241
    .line 242
    add-int/2addr v1, v0

    .line 243
    iput v1, p0, Lv0;->f:I

    .line 244
    .line 245
    return-void
.end method

.method public final t(III)V
    .registers 11

    .line 1
    iget-object v0, p0, Lx0;->w:Le6;

    .line 2
    .line 3
    if-eq p1, p2, :cond_1

    .line 4
    .line 5
    if-eq p1, p3, :cond_8

    .line 6
    .line 7
    if-eq p2, p3, :cond_8

    .line 8
    .line 9
    iget-object v1, v0, Le6;->b:[I

    .line 10
    .line 11
    iget-object v2, v0, Le6;->b:[I

    .line 12
    .line 13
    mul-int/lit8 v3, p1, 0x5

    .line 14
    .line 15
    add-int/lit8 v3, v3, 0x2

    .line 16
    .line 17
    aget v3, v1, v3

    .line 18
    .line 19
    if-ne v3, p2, :cond_0

    .line 20
    .line 21
    move p3, p2

    .line 22
    goto/16 :goto_5

    .line 23
    .line 24
    :cond_0
    mul-int/lit8 v4, p2, 0x5

    .line 25
    .line 26
    add-int/lit8 v4, v4, 0x2

    .line 27
    .line 28
    aget v4, v1, v4

    .line 29
    .line 30
    if-ne v4, p1, :cond_2

    .line 31
    .line 32
    :cond_1
    move p3, p1

    .line 33
    goto :goto_5

    .line 34
    :cond_2
    if-ne v3, v4, :cond_3

    .line 35
    .line 36
    move p3, v3

    .line 37
    goto :goto_5

    .line 38
    :cond_3
    const/4 v3, 0x0

    .line 39
    move v4, p1

    .line 40
    move v5, v3

    .line 41
    :goto_0
    if-lez v4, :cond_4

    .line 42
    .line 43
    if-eq v4, p3, :cond_4

    .line 44
    .line 45
    mul-int/lit8 v4, v4, 0x5

    .line 46
    .line 47
    add-int/lit8 v4, v4, 0x2

    .line 48
    .line 49
    aget v4, v2, v4

    .line 50
    .line 51
    add-int/lit8 v5, v5, 0x1

    .line 52
    .line 53
    goto :goto_0

    .line 54
    :cond_4
    move v4, p2

    .line 55
    move v6, v3

    .line 56
    :goto_1
    if-lez v4, :cond_5

    .line 57
    .line 58
    if-eq v4, p3, :cond_5

    .line 59
    .line 60
    mul-int/lit8 v4, v4, 0x5

    .line 61
    .line 62
    add-int/lit8 v4, v4, 0x2

    .line 63
    .line 64
    aget v4, v2, v4

    .line 65
    .line 66
    add-int/lit8 v6, v6, 0x1

    .line 67
    .line 68
    goto :goto_1

    .line 69
    :cond_5
    sub-int p3, v5, v6

    .line 70
    .line 71
    move v4, p1

    .line 72
    move v2, v3

    .line 73
    :goto_2
    if-ge v2, p3, :cond_6

    .line 74
    .line 75
    mul-int/lit8 v4, v4, 0x5

    .line 76
    .line 77
    add-int/lit8 v4, v4, 0x2

    .line 78
    .line 79
    aget v4, v1, v4

    .line 80
    .line 81
    add-int/lit8 v2, v2, 0x1

    .line 82
    .line 83
    goto :goto_2

    .line 84
    :cond_6
    sub-int/2addr v6, v5

    .line 85
    move p3, p2

    .line 86
    :goto_3
    if-ge v3, v6, :cond_7

    .line 87
    .line 88
    mul-int/lit8 p3, p3, 0x5

    .line 89
    .line 90
    add-int/lit8 p3, p3, 0x2

    .line 91
    .line 92
    aget p3, v1, p3

    .line 93
    .line 94
    add-int/lit8 v3, v3, 0x1

    .line 95
    .line 96
    goto :goto_3

    .line 97
    :cond_7
    move v2, p3

    .line 98
    move p3, v4

    .line 99
    :goto_4
    if-eq p3, v2, :cond_8

    .line 100
    .line 101
    mul-int/lit8 p3, p3, 0x5

    .line 102
    .line 103
    add-int/lit8 p3, p3, 0x2

    .line 104
    .line 105
    aget p3, v1, p3

    .line 106
    .line 107
    mul-int/lit8 v2, v2, 0x5

    .line 108
    .line 109
    add-int/lit8 v2, v2, 0x2

    .line 110
    .line 111
    aget v2, v1, v2

    .line 112
    .line 113
    goto :goto_4

    .line 114
    :cond_8
    :goto_5
    if-lez p1, :cond_a

    .line 115
    .line 116
    if-eq p1, p3, :cond_a

    .line 117
    .line 118
    iget-object v1, v0, Le6;->b:[I

    .line 119
    .line 120
    invoke-static {v1, p1}, Lf;->i([II)Z

    .line 121
    .line 122
    .line 123
    move-result v1

    .line 124
    if-eqz v1, :cond_9

    .line 125
    .line 126
    iget-object v1, p0, Lx0;->z:Lv0;

    .line 127
    .line 128
    invoke-virtual {v1}, Lv0;->a()V

    .line 129
    .line 130
    .line 131
    :cond_9
    iget-object v1, v0, Le6;->b:[I

    .line 132
    .line 133
    mul-int/lit8 p1, p1, 0x5

    .line 134
    .line 135
    add-int/lit8 p1, p1, 0x2

    .line 136
    .line 137
    aget p1, v1, p1

    .line 138
    .line 139
    goto :goto_5

    .line 140
    :cond_a
    invoke-virtual {p0, p2, p3}, Lx0;->i(II)V

    .line 141
    .line 142
    .line 143
    return-void
.end method

.method public final u()Ljava/lang/Object;
    .registers 2

    .line 1
    iget-boolean v0, p0, Lx0;->C:Z

    .line 2
    .line 3
    if-eqz v0, :cond_0

    .line 4
    .line 5
    sget-object p0, Lt0;->a:Ld1;

    .line 6
    .line 7
    return-object p0

    .line 8
    :cond_0
    iget-object p0, p0, Lx0;->w:Le6;

    .line 9
    .line 10
    invoke-virtual {p0}, Le6;->e()Ljava/lang/Object;

    .line 11
    .line 12
    .line 13
    move-result-object p0

    .line 14
    return-object p0
.end method

.method public final w()V
    .registers 37

    move-object/from16 v0, p0

    .line 1
    iget v1, v0, Lx0;->h:I

    if-nez v1, :cond_22

    .line 2
    invoke-virtual {v0}, Lx0;->o()Lo5;

    move-result-object v1

    if-eqz v1, :cond_0

    .line 3
    iget v3, v1, Lo5;->a:I

    or-int/lit8 v3, v3, 0x10

    .line 4
    iput v3, v1, Lo5;->a:I

    .line 5
    :cond_0
    iget-object v1, v0, Lx0;->m:Ljava/util/ArrayList;

    invoke-virtual {v1}, Ljava/util/ArrayList;->isEmpty()Z

    move-result v3

    if-eqz v3, :cond_2

    .line 6
    iget-object v1, v0, Lx0;->w:Le6;

    .line 7
    iget v2, v1, Le6;->i:I

    if-ltz v2, :cond_1

    .line 8
    iget-object v1, v1, Le6;->b:[I

    .line 9
    invoke-static {v1, v2}, Lf;->k([II)I

    move-result v4

    goto :goto_0

    :cond_1
    const/4 v4, 0x0

    .line 10
    :goto_0
    iput v4, v0, Lx0;->h:I

    .line 11
    iget-object v0, v0, Lx0;->w:Le6;

    invoke-virtual {v0}, Le6;->j()V

    return-void

    .line 12
    :cond_2
    iget-boolean v3, v0, Lx0;->v:Z

    const/4 v5, 0x1

    .line 13
    iput-boolean v5, v0, Lx0;->v:Z

    .line 14
    iget-object v6, v0, Lx0;->w:Le6;

    .line 15
    iget v7, v6, Le6;->i:I

    .line 16
    iget-object v8, v6, Le6;->b:[I

    mul-int/lit8 v9, v7, 0x5

    add-int/lit8 v9, v9, 0x3

    .line 17
    aget v8, v8, v9

    add-int/2addr v8, v7

    .line 18
    iget v10, v0, Lx0;->g:I

    .line 19
    iget v11, v0, Lx0;->D:I

    .line 20
    iget v12, v0, Lx0;->h:I

    .line 21
    iget v13, v0, Lx0;->i:I

    .line 22
    iget v6, v6, Le6;->g:I

    .line 23
    invoke-static {v1, v6}, Lm2;->d(Ljava/util/ArrayList;I)I

    move-result v6

    if-gez v6, :cond_3

    add-int/lit8 v6, v6, 0x1

    neg-int v6, v6

    .line 24
    :cond_3
    invoke-virtual {v1}, Ljava/util/ArrayList;->size()I

    move-result v14

    if-ge v6, v14, :cond_4

    .line 25
    invoke-virtual {v1, v6}, Ljava/util/ArrayList;->get(I)Ljava/lang/Object;

    move-result-object v6

    check-cast v6, Ln2;

    .line 26
    iget v14, v6, Ln2;->b:I

    if-lt v14, v8, :cond_5

    :cond_4
    const/4 v6, 0x0

    :cond_5
    move v15, v7

    const/4 v14, 0x0

    :goto_1
    if-eqz v6, :cond_1f

    const/16 v16, 0x0

    .line 27
    iget-object v2, v6, Ln2;->a:Lo5;

    .line 28
    iget v4, v6, Ln2;->b:I

    .line 29
    invoke-static {v1, v4}, Lm2;->d(Ljava/util/ArrayList;I)I

    move-result v5

    if-ltz v5, :cond_6

    .line 30
    invoke-virtual {v1, v5}, Ljava/util/ArrayList;->remove(I)Ljava/lang/Object;

    move-result-object v5

    check-cast v5, Ln2;

    .line 31
    :cond_6
    iget-object v5, v6, Ln2;->c:Ljava/lang/Object;

    if-nez v5, :cond_8

    invoke-virtual {v2}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    :cond_7
    move/from16 v32, v7

    move/from16 v28, v9

    move/from16 v29, v10

    move/from16 v30, v12

    move/from16 v31, v13

    goto/16 :goto_9

    .line 32
    :cond_8
    iget-object v6, v2, Lo5;->g:Ls3;

    if-eqz v6, :cond_7

    .line 33
    instance-of v6, v5, Lx3;

    if-eqz v6, :cond_7

    .line 34
    check-cast v5, Lx3;

    invoke-virtual {v5}, Lx3;->h()Z

    move-result v6

    const-wide/16 v18, 0x80

    const-wide/16 v20, 0xff

    const/16 v22, 0x7

    move/from16 v23, v6

    const-wide v24, -0x7f7f7f7f7f7f7f80L    # -2.937446524422997E-306

    if-eqz v23, :cond_c

    const/16 v23, 0x8

    .line 35
    iget-object v6, v5, Lx3;->b:[Ljava/lang/Object;

    .line 36
    iget-object v5, v5, Lx3;->a:[J

    move-object/from16 v26, v6

    .line 37
    array-length v6, v5

    add-int/lit8 v6, v6, -0x2

    if-ltz v6, :cond_c

    move-object/from16 v27, v5

    move/from16 v28, v9

    move/from16 v29, v10

    const/4 v5, 0x0

    .line 38
    :goto_2
    aget-wide v9, v27, v5

    move/from16 v30, v12

    move/from16 v31, v13

    not-long v12, v9

    shl-long v12, v12, v22

    and-long/2addr v12, v9

    and-long v12, v12, v24

    cmp-long v12, v12, v24

    if-eqz v12, :cond_b

    sub-int v12, v5, v6

    not-int v12, v12

    ushr-int/lit8 v12, v12, 0x1f

    rsub-int/lit8 v12, v12, 0x8

    const/4 v13, 0x0

    :goto_3
    if-ge v13, v12, :cond_a

    and-long v32, v9, v20

    cmp-long v32, v32, v18

    if-gez v32, :cond_9

    shl-int/lit8 v5, v5, 0x3

    add-int/2addr v5, v13

    .line 39
    aget-object v5, v26, v5

    move/from16 v32, v7

    goto/16 :goto_9

    :cond_9
    shr-long v9, v9, v23

    add-int/lit8 v13, v13, 0x1

    goto :goto_3

    :cond_a
    move/from16 v9, v23

    if-ne v12, v9, :cond_d

    :cond_b
    if-eq v5, v6, :cond_d

    add-int/lit8 v5, v5, 0x1

    move/from16 v12, v30

    move/from16 v13, v31

    const/16 v23, 0x8

    goto :goto_2

    :cond_c
    move/from16 v28, v9

    move/from16 v29, v10

    move/from16 v30, v12

    move/from16 v31, v13

    .line 40
    :cond_d
    iget-object v4, v0, Lx0;->u:Lm5;

    iget-object v5, v4, Lm5;->a:Ljava/util/ArrayList;

    .line 41
    invoke-virtual {v5, v2}, Ljava/util/ArrayList;->add(Ljava/lang/Object;)Z

    .line 42
    iget-object v5, v2, Lo5;->b:Lb1;

    if-eqz v5, :cond_13

    .line 43
    iget-object v6, v2, Lo5;->f:Lq3;

    if-eqz v6, :cond_13

    const/4 v9, 0x1

    .line 44
    invoke-virtual {v2, v9}, Lo5;->d(Z)V

    .line 45
    :try_start_0
    iget-object v9, v6, Lq3;->b:[Ljava/lang/Object;

    .line 46
    iget-object v10, v6, Lq3;->c:[I

    .line 47
    iget-object v6, v6, Lq3;->a:[J

    .line 48
    array-length v12, v6

    add-int/lit8 v12, v12, -0x2

    if-ltz v12, :cond_11

    move-object/from16 v26, v9

    move-object/from16 v27, v10

    const/4 v13, 0x0

    .line 49
    :goto_4
    aget-wide v9, v6, v13

    move-object/from16 v33, v6

    move/from16 v32, v7

    not-long v6, v9

    shl-long v6, v6, v22

    and-long/2addr v6, v9

    and-long v6, v6, v24

    cmp-long v6, v6, v24

    if-eqz v6, :cond_10

    sub-int v6, v13, v12

    not-int v6, v6

    ushr-int/lit8 v6, v6, 0x1f

    const/16 v23, 0x8

    rsub-int/lit8 v6, v6, 0x8

    const/4 v7, 0x0

    :goto_5
    if-ge v7, v6, :cond_f

    and-long v34, v9, v20

    cmp-long v34, v34, v18

    if-gez v34, :cond_e

    shl-int/lit8 v34, v13, 0x3

    add-int v34, v34, v7

    move/from16 v35, v7

    .line 50
    aget-object v7, v26, v34

    aget v34, v27, v34

    .line 51
    invoke-virtual {v5, v7}, Lb1;->m(Ljava/lang/Object;)V
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    :goto_6
    const/16 v7, 0x8

    goto :goto_7

    :cond_e
    move/from16 v35, v7

    goto :goto_6

    :goto_7
    shr-long/2addr v9, v7

    add-int/lit8 v23, v35, 0x1

    move/from16 v7, v23

    goto :goto_5

    :cond_f
    const/16 v7, 0x8

    if-ne v6, v7, :cond_12

    :cond_10
    if-eq v13, v12, :cond_12

    add-int/lit8 v13, v13, 0x1

    move/from16 v7, v32

    move-object/from16 v6, v33

    goto :goto_4

    :cond_11
    move/from16 v32, v7

    :cond_12
    const/4 v5, 0x0

    .line 52
    invoke-virtual {v2, v5}, Lo5;->d(Z)V

    goto :goto_8

    :catchall_0
    move-exception v0

    const/4 v5, 0x0

    invoke-virtual {v2, v5}, Lo5;->d(Z)V

    throw v0

    :cond_13
    move/from16 v32, v7

    .line 53
    :goto_8
    iget-object v2, v4, Lm5;->a:Ljava/util/ArrayList;

    .line 54
    invoke-virtual {v2}, Ljava/util/ArrayList;->size()I

    move-result v4

    const/16 v17, 0x1

    add-int/lit8 v4, v4, -0x1

    .line 55
    invoke-virtual {v2, v4}, Ljava/util/ArrayList;->remove(I)Ljava/lang/Object;

    move/from16 v6, v32

    goto/16 :goto_f

    .line 56
    :goto_9
    iget-object v5, v0, Lx0;->w:Le6;

    invoke-virtual {v5, v4}, Le6;->h(I)V

    .line 57
    iget-object v5, v0, Lx0;->w:Le6;

    .line 58
    iget v5, v5, Le6;->g:I

    move/from16 v6, v32

    .line 59
    invoke-virtual {v0, v15, v5, v6}, Lx0;->t(III)V

    .line 60
    iget-object v7, v0, Lx0;->w:Le6;

    .line 61
    iget-object v7, v7, Le6;->b:[I

    mul-int/lit8 v9, v5, 0x5

    add-int/lit8 v9, v9, 0x2

    .line 62
    aget v7, v7, v9

    :goto_a
    if-eq v7, v6, :cond_14

    .line 63
    iget-object v10, v0, Lx0;->w:Le6;

    .line 64
    iget-object v10, v10, Le6;->b:[I

    .line 65
    invoke-static {v10, v7}, Lf;->i([II)Z

    move-result v10

    if-nez v10, :cond_14

    .line 66
    iget-object v10, v0, Lx0;->w:Le6;

    .line 67
    iget-object v10, v10, Le6;->b:[I

    mul-int/lit8 v7, v7, 0x5

    add-int/lit8 v7, v7, 0x2

    .line 68
    aget v7, v10, v7

    goto :goto_a

    .line 69
    :cond_14
    iget-object v10, v0, Lx0;->w:Le6;

    .line 70
    iget-object v10, v10, Le6;->b:[I

    .line 71
    invoke-static {v10, v7}, Lf;->i([II)Z

    move-result v10

    if-eqz v10, :cond_15

    const/4 v10, 0x0

    goto :goto_b

    :cond_15
    move/from16 v10, v29

    :goto_b
    if-eq v7, v5, :cond_18

    .line 72
    invoke-virtual {v0, v7}, Lx0;->J(I)I

    move-result v12

    iget-object v13, v0, Lx0;->w:Le6;

    .line 73
    iget-object v13, v13, Le6;->b:[I

    .line 74
    invoke-static {v13, v5}, Lf;->k([II)I

    move-result v13

    sub-int/2addr v12, v13

    add-int/2addr v12, v10

    :cond_16
    if-ge v10, v12, :cond_18

    if-eq v7, v4, :cond_18

    add-int/lit8 v7, v7, 0x1

    :goto_c
    if-ge v7, v4, :cond_18

    .line 75
    iget-object v13, v0, Lx0;->w:Le6;

    .line 76
    iget-object v13, v13, Le6;->b:[I

    mul-int/lit8 v14, v7, 0x5

    add-int/lit8 v14, v14, 0x3

    .line 77
    aget v14, v13, v14

    add-int/2addr v14, v7

    if-lt v4, v14, :cond_16

    .line 78
    invoke-static {v13, v7}, Lf;->i([II)Z

    move-result v13

    if-eqz v13, :cond_17

    const/4 v7, 0x1

    goto :goto_d

    .line 79
    :cond_17
    invoke-virtual {v0, v7}, Lx0;->J(I)I

    move-result v7

    :goto_d
    add-int/2addr v10, v7

    move v7, v14

    goto :goto_c

    .line 80
    :cond_18
    iput v10, v0, Lx0;->g:I

    .line 81
    invoke-virtual {v0, v5}, Lx0;->r(I)I

    move-result v4

    iput v4, v0, Lx0;->i:I

    .line 82
    iget-object v4, v0, Lx0;->w:Le6;

    .line 83
    iget-object v4, v4, Le6;->b:[I

    .line 84
    aget v4, v4, v9

    .line 85
    invoke-virtual {v0, v4}, Lx0;->r(I)I

    move-result v7

    .line 86
    invoke-virtual {v0, v4, v7, v6, v11}, Lx0;->g(IIII)I

    move-result v4

    iput v4, v0, Lx0;->D:I

    .line 87
    iget-object v2, v2, Lo5;->d:Lu1;

    const/16 v17, 0x1

    if-eqz v2, :cond_19

    .line 88
    invoke-static/range {v17 .. v17}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v4

    invoke-interface {v2, v0, v4}, Lu1;->f(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;

    sget-object v2, Ld1;->k:Ld1;

    goto :goto_e

    :cond_19
    move-object/from16 v2, v16

    :goto_e
    if-eqz v2, :cond_1e

    .line 89
    iget-object v2, v0, Lx0;->w:Le6;

    .line 90
    iget-object v4, v2, Le6;->b:[I

    .line 91
    aget v4, v4, v28

    add-int/2addr v4, v6

    .line 92
    iget v7, v2, Le6;->g:I

    if-lt v7, v6, :cond_1d

    if-gt v7, v4, :cond_1d

    .line 93
    iput v6, v2, Le6;->i:I

    .line 94
    iput v4, v2, Le6;->h:I

    const/4 v4, 0x0

    .line 95
    iput v4, v2, Le6;->l:I

    .line 96
    iput v4, v2, Le6;->m:I

    move v15, v5

    move/from16 v14, v17

    .line 97
    :goto_f
    iget-object v2, v0, Lx0;->w:Le6;

    .line 98
    iget v2, v2, Le6;->g:I

    .line 99
    invoke-static {v1, v2}, Lm2;->d(Ljava/util/ArrayList;I)I

    move-result v2

    if-gez v2, :cond_1a

    add-int/lit8 v2, v2, 0x1

    neg-int v2, v2

    .line 100
    :cond_1a
    invoke-virtual {v1}, Ljava/util/ArrayList;->size()I

    move-result v5

    if-ge v2, v5, :cond_1b

    .line 101
    invoke-virtual {v1, v2}, Ljava/util/ArrayList;->get(I)Ljava/lang/Object;

    move-result-object v2

    check-cast v2, Ln2;

    .line 102
    iget v5, v2, Ln2;->b:I

    if-lt v5, v8, :cond_1c

    :cond_1b
    move-object/from16 v2, v16

    :cond_1c
    move v7, v6

    move/from16 v9, v28

    move/from16 v10, v29

    move/from16 v12, v30

    move/from16 v13, v31

    move-object v6, v2

    goto/16 :goto_1

    .line 103
    :cond_1d
    new-instance v0, Ljava/lang/StringBuilder;

    const-string v1, "Index "

    invoke-direct {v0, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    invoke-virtual {v0, v6}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    const-string v1, " is not a parent of "

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v0, v7}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    .line 104
    invoke-static {v0}, Lm2;->b(Ljava/lang/String;)V

    throw v16

    .line 105
    :cond_1e
    new-instance v0, Ljava/lang/IllegalStateException;

    const-string v1, "Invalid restart scope"

    invoke-direct {v0, v1}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    throw v0

    :cond_1f
    move v6, v7

    move/from16 v29, v10

    move/from16 v30, v12

    move/from16 v31, v13

    const/4 v4, 0x0

    if-eqz v14, :cond_20

    .line 106
    invoke-virtual {v0, v15, v6, v6}, Lx0;->t(III)V

    .line 107
    iget-object v1, v0, Lx0;->w:Le6;

    invoke-virtual {v1}, Le6;->j()V

    .line 108
    invoke-virtual {v0, v6}, Lx0;->J(I)I

    move-result v1

    add-int v10, v29, v1

    .line 109
    iput v10, v0, Lx0;->g:I

    add-int v12, v30, v1

    .line 110
    iput v12, v0, Lx0;->h:I

    move/from16 v1, v31

    .line 111
    iput v1, v0, Lx0;->i:I

    goto :goto_10

    .line 112
    :cond_20
    iget-object v1, v0, Lx0;->w:Le6;

    .line 113
    iget v2, v1, Le6;->i:I

    if-ltz v2, :cond_21

    .line 114
    iget-object v1, v1, Le6;->b:[I

    .line 115
    invoke-static {v1, v2}, Lf;->k([II)I

    move-result v4

    .line 116
    :cond_21
    iput v4, v0, Lx0;->h:I

    .line 117
    iget-object v1, v0, Lx0;->w:Le6;

    invoke-virtual {v1}, Le6;->j()V

    .line 118
    :goto_10
    iput v11, v0, Lx0;->D:I

    .line 119
    iput-boolean v3, v0, Lx0;->v:Z

    return-void

    :cond_22
    const/16 v16, 0x0

    .line 120
    const-string v0, "No nodes can be emitted before calling skipAndEndGroup"

    .line 121
    invoke-static {v0}, Lm2;->b(Ljava/lang/String;)V

    throw v16
.end method

.method public final x(Ljava/lang/String;)V
    .registers 3

    .line 1
    iget-boolean v0, p0, Lx0;->C:Z

    .line 2
    .line 3
    if-eqz v0, :cond_0

    .line 4
    .line 5
    iget-boolean v0, p0, Lx0;->s:Z

    .line 6
    .line 7
    if-eqz v0, :cond_0

    .line 8
    .line 9
    iget-object p0, p0, Lx0;->y:Lh6;

    .line 10
    .line 11
    iget v0, p0, Lh6;->n:I

    .line 12
    .line 13
    if-lez v0, :cond_0

    .line 14
    .line 15
    iget v0, p0, Lh6;->v:I

    .line 16
    .line 17
    invoke-virtual {p0, v0, p1}, Lh6;->r(ILjava/lang/String;)Ld2;

    .line 18
    .line 19
    .line 20
    :cond_0
    return-void
.end method

.method public final y()V
    .registers 3

    .line 1
    iget-boolean v0, p0, Lx0;->C:Z

    .line 2
    .line 3
    if-eqz v0, :cond_0

    .line 4
    .line 5
    iget-boolean v0, p0, Lx0;->s:Z

    .line 6
    .line 7
    if-eqz v0, :cond_0

    .line 8
    .line 9
    iget-object p0, p0, Lx0;->y:Lh6;

    .line 10
    .line 11
    iget v0, p0, Lh6;->n:I

    .line 12
    .line 13
    if-lez v0, :cond_0

    .line 14
    .line 15
    iget v0, p0, Lh6;->v:I

    .line 16
    .line 17
    const/4 v1, 0x0

    .line 18
    invoke-virtual {p0, v0, v1}, Lh6;->r(ILjava/lang/String;)Ld2;

    .line 19
    .line 20
    .line 21
    move-result-object v0

    .line 22
    if-eqz v0, :cond_0

    .line 23
    .line 24
    invoke-virtual {p0}, Lh6;->n()I

    .line 25
    .line 26
    .line 27
    invoke-virtual {v0}, Ld2;->b()Ld2;

    .line 28
    .line 29
    .line 30
    move-result-object p0

    .line 31
    const/4 v0, 0x1

    .line 32
    iput-boolean v0, p0, Ld2;->b:Z

    .line 33
    .line 34
    :cond_0
    return-void
.end method

.method public final z(ILjava/lang/String;)V
    .registers 43

    .line 1
    move-object/from16 v0, p0

    .line 2
    .line 3
    move/from16 v1, p1

    .line 4
    .line 5
    iget-boolean v2, v0, Lx0;->C:Z

    .line 6
    .line 7
    if-eqz v2, :cond_12

    .line 8
    .line 9
    iget-boolean v2, v0, Lx0;->s:Z

    .line 10
    .line 11
    if-eqz v2, :cond_12

    .line 12
    .line 13
    iget-object v0, v0, Lx0;->y:Lh6;

    .line 14
    .line 15
    iget v2, v0, Lh6;->n:I

    .line 16
    .line 17
    if-lez v2, :cond_12

    .line 18
    .line 19
    iget-object v2, v0, Lh6;->f:Lo3;

    .line 20
    .line 21
    if-eqz v2, :cond_10

    .line 22
    .line 23
    iget v3, v0, Lh6;->v:I

    .line 24
    .line 25
    iget-object v4, v0, Lh6;->b:[I

    .line 26
    .line 27
    invoke-virtual {v0, v3}, Lh6;->p(I)I

    .line 28
    .line 29
    .line 30
    move-result v3

    .line 31
    const/4 v5, 0x5

    .line 32
    mul-int/2addr v3, v5

    .line 33
    aget v3, v4, v3

    .line 34
    .line 35
    invoke-virtual {v2, v1}, Lo3;->b(I)Ljava/lang/Object;

    .line 36
    .line 37
    .line 38
    move-result-object v4

    .line 39
    check-cast v4, Lp3;

    .line 40
    .line 41
    const/4 v6, 0x6

    .line 42
    if-nez v4, :cond_0

    .line 43
    .line 44
    new-instance v4, Lp3;

    .line 45
    .line 46
    invoke-direct {v4, v6}, Lp3;-><init>(I)V

    .line 47
    .line 48
    .line 49
    invoke-virtual {v2, v1, v4}, Lo3;->d(ILjava/lang/Object;)V

    .line 50
    .line 51
    .line 52
    :cond_0
    invoke-static {v3}, Ljava/lang/Integer;->hashCode(I)I

    .line 53
    .line 54
    .line 55
    move-result v2

    .line 56
    const v7, -0x3361d2af    # -8.293031E7f

    .line 57
    .line 58
    .line 59
    mul-int/2addr v2, v7

    .line 60
    shl-int/lit8 v8, v2, 0x10

    .line 61
    .line 62
    xor-int/2addr v2, v8

    .line 63
    ushr-int/lit8 v8, v2, 0x7

    .line 64
    .line 65
    and-int/lit8 v2, v2, 0x7f

    .line 66
    .line 67
    iget v9, v4, Lp3;->c:I

    .line 68
    .line 69
    and-int v10, v8, v9

    .line 70
    .line 71
    const/4 v12, 0x0

    .line 72
    :goto_0
    iget-object v13, v4, Lp3;->a:[J

    .line 73
    .line 74
    shr-int/lit8 v14, v10, 0x3

    .line 75
    .line 76
    and-int/lit8 v15, v10, 0x7

    .line 77
    .line 78
    shl-int/lit8 v15, v15, 0x3

    .line 79
    .line 80
    aget-wide v16, v13, v14

    .line 81
    .line 82
    ushr-long v16, v16, v15

    .line 83
    .line 84
    const/16 v18, 0x1

    .line 85
    .line 86
    add-int/lit8 v14, v14, 0x1

    .line 87
    .line 88
    aget-wide v19, v13, v14

    .line 89
    .line 90
    rsub-int/lit8 v13, v15, 0x40

    .line 91
    .line 92
    shl-long v19, v19, v13

    .line 93
    .line 94
    int-to-long v13, v15

    .line 95
    neg-long v13, v13

    .line 96
    const/16 v15, 0x3f

    .line 97
    .line 98
    shr-long/2addr v13, v15

    .line 99
    and-long v19, v19, v13

    .line 100
    .line 101
    or-long v13, v16, v19

    .line 102
    .line 103
    move/from16 p0, v5

    .line 104
    .line 105
    move/from16 p2, v6

    .line 106
    .line 107
    int-to-long v5, v2

    .line 108
    const-wide v15, 0x101010101010101L

    .line 109
    .line 110
    .line 111
    .line 112
    .line 113
    mul-long v19, v5, v15

    .line 114
    .line 115
    move/from16 v21, v12

    .line 116
    .line 117
    const/16 v17, 0x0

    .line 118
    .line 119
    xor-long v11, v13, v19

    .line 120
    .line 121
    sub-long v15, v11, v15

    .line 122
    .line 123
    not-long v11, v11

    .line 124
    and-long/2addr v15, v11

    .line 125
    const-wide v11, -0x7f7f7f7f7f7f7f80L    # -2.937446524422997E-306

    .line 126
    .line 127
    .line 128
    .line 129
    .line 130
    and-long/2addr v15, v11

    .line 131
    :goto_1
    const-wide/16 v19, 0x0

    .line 132
    .line 133
    cmp-long v22, v15, v19

    .line 134
    .line 135
    if-eqz v22, :cond_2

    .line 136
    .line 137
    invoke-static/range {v15 .. v16}, Ljava/lang/Long;->numberOfTrailingZeros(J)I

    .line 138
    .line 139
    .line 140
    move-result v19

    .line 141
    shr-int/lit8 v19, v19, 0x3

    .line 142
    .line 143
    add-int v19, v10, v19

    .line 144
    .line 145
    and-int v19, v19, v9

    .line 146
    .line 147
    move/from16 v22, v7

    .line 148
    .line 149
    iget-object v7, v4, Lp3;->b:[I

    .line 150
    .line 151
    aget v7, v7, v19

    .line 152
    .line 153
    if-ne v7, v3, :cond_1

    .line 154
    .line 155
    move v15, v3

    .line 156
    goto/16 :goto_c

    .line 157
    .line 158
    :cond_1
    const-wide/16 v19, 0x1

    .line 159
    .line 160
    sub-long v19, v15, v19

    .line 161
    .line 162
    and-long v15, v15, v19

    .line 163
    .line 164
    move/from16 v7, v22

    .line 165
    .line 166
    goto :goto_1

    .line 167
    :cond_2
    move/from16 v22, v7

    .line 168
    .line 169
    move-wide v15, v11

    .line 170
    not-long v11, v13

    .line 171
    shl-long v11, v11, p2

    .line 172
    .line 173
    and-long/2addr v13, v11

    .line 174
    and-long/2addr v13, v15

    .line 175
    cmp-long v7, v13, v19

    .line 176
    .line 177
    const/16 v11, 0x8

    .line 178
    .line 179
    if-eqz v7, :cond_f

    .line 180
    .line 181
    invoke-virtual {v4, v8}, Lp3;->a(I)I

    .line 182
    .line 183
    .line 184
    move-result v2

    .line 185
    iget v7, v4, Lp3;->e:I

    .line 186
    .line 187
    const-wide/16 v12, 0xff

    .line 188
    .line 189
    if-nez v7, :cond_d

    .line 190
    .line 191
    iget-object v7, v4, Lp3;->a:[J

    .line 192
    .line 193
    shr-int/lit8 v14, v2, 0x3

    .line 194
    .line 195
    aget-wide v14, v7, v14

    .line 196
    .line 197
    and-int/lit8 v7, v2, 0x7

    .line 198
    .line 199
    shl-int/lit8 v7, v7, 0x3

    .line 200
    .line 201
    shr-long/2addr v14, v7

    .line 202
    and-long/2addr v14, v12

    .line 203
    const-wide/16 v19, 0xfe

    .line 204
    .line 205
    cmp-long v7, v14, v19

    .line 206
    .line 207
    if-eqz v7, :cond_d

    .line 208
    .line 209
    iget v2, v4, Lp3;->c:I

    .line 210
    .line 211
    if-le v2, v11, :cond_b

    .line 212
    .line 213
    iget v7, v4, Lp3;->d:I

    .line 214
    .line 215
    int-to-long v14, v7

    .line 216
    shl-long v14, v14, p0

    .line 217
    .line 218
    const-wide/16 v23, 0x80

    .line 219
    .line 220
    int-to-long v9, v2

    .line 221
    const-wide/16 v25, 0x19

    .line 222
    .line 223
    mul-long v9, v9, v25

    .line 224
    .line 225
    invoke-static {v14, v15, v9, v10}, Ljava/lang/Long;->compareUnsigned(JJ)I

    .line 226
    .line 227
    .line 228
    move-result v2

    .line 229
    if-gtz v2, :cond_a

    .line 230
    .line 231
    iget-object v2, v4, Lp3;->a:[J

    .line 232
    .line 233
    iget v7, v4, Lp3;->c:I

    .line 234
    .line 235
    iget-object v9, v4, Lp3;->b:[I

    .line 236
    .line 237
    invoke-static {v2, v7}, Ly5;->a([JI)V

    .line 238
    .line 239
    .line 240
    move/from16 v14, v17

    .line 241
    .line 242
    const/4 v15, -0x1

    .line 243
    :goto_2
    if-eq v14, v7, :cond_8

    .line 244
    .line 245
    shr-int/lit8 v16, v14, 0x3

    .line 246
    .line 247
    aget-wide v25, v2, v16

    .line 248
    .line 249
    and-int/lit8 v21, v14, 0x7

    .line 250
    .line 251
    shl-int/lit8 v21, v21, 0x3

    .line 252
    .line 253
    shr-long v25, v25, v21

    .line 254
    .line 255
    and-long v25, v25, v12

    .line 256
    .line 257
    cmp-long v27, v25, v23

    .line 258
    .line 259
    if-nez v27, :cond_3

    .line 260
    .line 261
    add-int/lit8 v15, v14, 0x1

    .line 262
    .line 263
    move/from16 v39, v15

    .line 264
    .line 265
    move v15, v14

    .line 266
    move/from16 v14, v39

    .line 267
    .line 268
    goto :goto_2

    .line 269
    :cond_3
    cmp-long v25, v25, v19

    .line 270
    .line 271
    if-eqz v25, :cond_4

    .line 272
    .line 273
    add-int/lit8 v14, v14, 0x1

    .line 274
    .line 275
    goto :goto_2

    .line 276
    :cond_4
    aget v25, v9, v14

    .line 277
    .line 278
    invoke-static/range {v25 .. v25}, Ljava/lang/Integer;->hashCode(I)I

    .line 279
    .line 280
    .line 281
    move-result v25

    .line 282
    mul-int v25, v25, v22

    .line 283
    .line 284
    shl-int/lit8 v26, v25, 0x10

    .line 285
    .line 286
    xor-int v25, v25, v26

    .line 287
    .line 288
    move/from16 v26, v11

    .line 289
    .line 290
    ushr-int/lit8 v11, v25, 0x7

    .line 291
    .line 292
    invoke-virtual {v4, v11}, Lp3;->a(I)I

    .line 293
    .line 294
    .line 295
    move-result v27

    .line 296
    and-int/2addr v11, v7

    .line 297
    sub-int v28, v27, v11

    .line 298
    .line 299
    and-int v28, v28, v7

    .line 300
    .line 301
    move-wide/from16 v29, v12

    .line 302
    .line 303
    div-int/lit8 v12, v28, 0x8

    .line 304
    .line 305
    sub-int v11, v14, v11

    .line 306
    .line 307
    and-int/2addr v11, v7

    .line 308
    div-int/lit8 v11, v11, 0x8

    .line 309
    .line 310
    const-wide v31, 0xffffffffffffffL

    .line 311
    .line 312
    .line 313
    .line 314
    .line 315
    const-wide/high16 v33, -0x8000000000000000L

    .line 316
    .line 317
    if-ne v12, v11, :cond_5

    .line 318
    .line 319
    and-int/lit8 v11, v25, 0x7f

    .line 320
    .line 321
    int-to-long v11, v11

    .line 322
    aget-wide v27, v2, v16

    .line 323
    .line 324
    move-wide/from16 v35, v11

    .line 325
    .line 326
    shl-long v10, v29, v21

    .line 327
    .line 328
    not-long v10, v10

    .line 329
    and-long v27, v27, v10

    .line 330
    .line 331
    shl-long v11, v35, v21

    .line 332
    .line 333
    or-long v27, v27, v11

    .line 334
    .line 335
    aput-wide v27, v2, v16

    .line 336
    .line 337
    array-length v10, v2

    .line 338
    add-int/lit8 v10, v10, -0x1

    .line 339
    .line 340
    aget-wide v11, v2, v17

    .line 341
    .line 342
    and-long v11, v11, v31

    .line 343
    .line 344
    or-long v11, v11, v33

    .line 345
    .line 346
    aput-wide v11, v2, v10

    .line 347
    .line 348
    add-int/lit8 v14, v14, 0x1

    .line 349
    .line 350
    move/from16 v11, v26

    .line 351
    .line 352
    move-wide/from16 v12, v29

    .line 353
    .line 354
    goto :goto_2

    .line 355
    :cond_5
    shr-int/lit8 v10, v27, 0x3

    .line 356
    .line 357
    aget-wide v11, v2, v10

    .line 358
    .line 359
    and-int/lit8 v13, v27, 0x7

    .line 360
    .line 361
    shl-int/lit8 v13, v13, 0x3

    .line 362
    .line 363
    shr-long v35, v11, v13

    .line 364
    .line 365
    and-long v35, v35, v29

    .line 366
    .line 367
    cmp-long v28, v35, v23

    .line 368
    .line 369
    if-nez v28, :cond_6

    .line 370
    .line 371
    and-int/lit8 v15, v25, 0x7f

    .line 372
    .line 373
    move-wide/from16 v35, v5

    .line 374
    .line 375
    int-to-long v5, v15

    .line 376
    move-wide/from16 v37, v5

    .line 377
    .line 378
    shl-long v5, v29, v13

    .line 379
    .line 380
    not-long v5, v5

    .line 381
    and-long/2addr v11, v5

    .line 382
    shl-long v5, v37, v13

    .line 383
    .line 384
    or-long/2addr v11, v5

    .line 385
    aput-wide v11, v2, v10

    .line 386
    .line 387
    aget-wide v5, v2, v16

    .line 388
    .line 389
    shl-long v12, v29, v21

    .line 390
    .line 391
    not-long v10, v12

    .line 392
    and-long/2addr v5, v10

    .line 393
    shl-long v10, v23, v21

    .line 394
    .line 395
    or-long/2addr v5, v10

    .line 396
    aput-wide v5, v2, v16

    .line 397
    .line 398
    aget v5, v9, v14

    .line 399
    .line 400
    aput v5, v9, v27

    .line 401
    .line 402
    aput v17, v9, v14

    .line 403
    .line 404
    move v15, v14

    .line 405
    goto :goto_3

    .line 406
    :cond_6
    move-wide/from16 v35, v5

    .line 407
    .line 408
    and-int/lit8 v5, v25, 0x7f

    .line 409
    .line 410
    int-to-long v5, v5

    .line 411
    move-wide/from16 v37, v5

    .line 412
    .line 413
    shl-long v5, v29, v13

    .line 414
    .line 415
    not-long v5, v5

    .line 416
    and-long/2addr v11, v5

    .line 417
    shl-long v5, v37, v13

    .line 418
    .line 419
    or-long/2addr v11, v5

    .line 420
    aput-wide v11, v2, v10

    .line 421
    .line 422
    const/4 v5, -0x1

    .line 423
    if-ne v15, v5, :cond_7

    .line 424
    .line 425
    add-int/lit8 v6, v14, 0x1

    .line 426
    .line 427
    invoke-static {v2, v6, v7}, Ly5;->b([JII)I

    .line 428
    .line 429
    .line 430
    move-result v15

    .line 431
    :cond_7
    aget v6, v9, v27

    .line 432
    .line 433
    aput v6, v9, v15

    .line 434
    .line 435
    aget v6, v9, v14

    .line 436
    .line 437
    aput v6, v9, v27

    .line 438
    .line 439
    aget v6, v9, v15

    .line 440
    .line 441
    aput v6, v9, v14

    .line 442
    .line 443
    add-int/lit8 v14, v14, -0x1

    .line 444
    .line 445
    :goto_3
    array-length v6, v2

    .line 446
    add-int/lit8 v6, v6, -0x1

    .line 447
    .line 448
    aget-wide v10, v2, v17

    .line 449
    .line 450
    and-long v10, v10, v31

    .line 451
    .line 452
    or-long v10, v10, v33

    .line 453
    .line 454
    aput-wide v10, v2, v6

    .line 455
    .line 456
    add-int/lit8 v14, v14, 0x1

    .line 457
    .line 458
    move/from16 v11, v26

    .line 459
    .line 460
    move-wide/from16 v12, v29

    .line 461
    .line 462
    move-wide/from16 v5, v35

    .line 463
    .line 464
    goto/16 :goto_2

    .line 465
    .line 466
    :cond_8
    move-wide/from16 v35, v5

    .line 467
    .line 468
    move-wide/from16 v29, v12

    .line 469
    .line 470
    iget v2, v4, Lp3;->c:I

    .line 471
    .line 472
    invoke-static {v2}, Ly5;->c(I)I

    .line 473
    .line 474
    .line 475
    move-result v2

    .line 476
    iget v5, v4, Lp3;->d:I

    .line 477
    .line 478
    sub-int/2addr v2, v5

    .line 479
    iput v2, v4, Lp3;->e:I

    .line 480
    .line 481
    :cond_9
    move v15, v3

    .line 482
    goto/16 :goto_8

    .line 483
    .line 484
    :cond_a
    :goto_4
    move-wide/from16 v35, v5

    .line 485
    .line 486
    move-wide/from16 v29, v12

    .line 487
    .line 488
    goto :goto_5

    .line 489
    :cond_b
    const-wide/16 v23, 0x80

    .line 490
    .line 491
    goto :goto_4

    .line 492
    :goto_5
    iget v2, v4, Lp3;->c:I

    .line 493
    .line 494
    invoke-static {v2}, Ly5;->d(I)I

    .line 495
    .line 496
    .line 497
    move-result v2

    .line 498
    iget-object v5, v4, Lp3;->a:[J

    .line 499
    .line 500
    iget-object v6, v4, Lp3;->b:[I

    .line 501
    .line 502
    iget v7, v4, Lp3;->c:I

    .line 503
    .line 504
    invoke-virtual {v4, v2}, Lp3;->b(I)V

    .line 505
    .line 506
    .line 507
    iget-object v2, v4, Lp3;->a:[J

    .line 508
    .line 509
    iget-object v9, v4, Lp3;->b:[I

    .line 510
    .line 511
    iget v10, v4, Lp3;->c:I

    .line 512
    .line 513
    move/from16 v11, v17

    .line 514
    .line 515
    :goto_6
    if-ge v11, v7, :cond_9

    .line 516
    .line 517
    shr-int/lit8 v12, v11, 0x3

    .line 518
    .line 519
    aget-wide v12, v5, v12

    .line 520
    .line 521
    and-int/lit8 v14, v11, 0x7

    .line 522
    .line 523
    shl-int/lit8 v14, v14, 0x3

    .line 524
    .line 525
    shr-long/2addr v12, v14

    .line 526
    and-long v12, v12, v29

    .line 527
    .line 528
    cmp-long v12, v12, v23

    .line 529
    .line 530
    if-gez v12, :cond_c

    .line 531
    .line 532
    aget v12, v6, v11

    .line 533
    .line 534
    invoke-static {v12}, Ljava/lang/Integer;->hashCode(I)I

    .line 535
    .line 536
    .line 537
    move-result v13

    .line 538
    mul-int v13, v13, v22

    .line 539
    .line 540
    shl-int/lit8 v14, v13, 0x10

    .line 541
    .line 542
    xor-int/2addr v13, v14

    .line 543
    ushr-int/lit8 v14, v13, 0x7

    .line 544
    .line 545
    invoke-virtual {v4, v14}, Lp3;->a(I)I

    .line 546
    .line 547
    .line 548
    move-result v14

    .line 549
    and-int/lit8 v13, v13, 0x7f

    .line 550
    .line 551
    move-object/from16 v16, v2

    .line 552
    .line 553
    move v15, v3

    .line 554
    int-to-long v2, v13

    .line 555
    shr-int/lit8 v13, v14, 0x3

    .line 556
    .line 557
    and-int/lit8 v19, v14, 0x7

    .line 558
    .line 559
    shl-int/lit8 v19, v19, 0x3

    .line 560
    .line 561
    aget-wide v20, v16, v13

    .line 562
    .line 563
    move-wide/from16 v25, v2

    .line 564
    .line 565
    shl-long v2, v29, v19

    .line 566
    .line 567
    not-long v2, v2

    .line 568
    and-long v20, v20, v2

    .line 569
    .line 570
    shl-long v2, v25, v19

    .line 571
    .line 572
    or-long v20, v20, v2

    .line 573
    .line 574
    aput-wide v20, v16, v13

    .line 575
    .line 576
    add-int/lit8 v2, v14, -0x7

    .line 577
    .line 578
    and-int/2addr v2, v10

    .line 579
    and-int/lit8 v3, v10, 0x7

    .line 580
    .line 581
    add-int/2addr v2, v3

    .line 582
    shr-int/lit8 v2, v2, 0x3

    .line 583
    .line 584
    aput-wide v20, v16, v2

    .line 585
    .line 586
    aput v12, v9, v14

    .line 587
    .line 588
    goto :goto_7

    .line 589
    :cond_c
    move-object/from16 v16, v2

    .line 590
    .line 591
    move v15, v3

    .line 592
    :goto_7
    add-int/lit8 v11, v11, 0x1

    .line 593
    .line 594
    move v3, v15

    .line 595
    move-object/from16 v2, v16

    .line 596
    .line 597
    goto :goto_6

    .line 598
    :goto_8
    invoke-virtual {v4, v8}, Lp3;->a(I)I

    .line 599
    .line 600
    .line 601
    move-result v2

    .line 602
    :goto_9
    move/from16 v19, v2

    .line 603
    .line 604
    goto :goto_a

    .line 605
    :cond_d
    move v15, v3

    .line 606
    move-wide/from16 v35, v5

    .line 607
    .line 608
    move-wide/from16 v29, v12

    .line 609
    .line 610
    const-wide/16 v23, 0x80

    .line 611
    .line 612
    goto :goto_9

    .line 613
    :goto_a
    iget v2, v4, Lp3;->d:I

    .line 614
    .line 615
    add-int/lit8 v2, v2, 0x1

    .line 616
    .line 617
    iput v2, v4, Lp3;->d:I

    .line 618
    .line 619
    iget v2, v4, Lp3;->e:I

    .line 620
    .line 621
    iget-object v3, v4, Lp3;->a:[J

    .line 622
    .line 623
    shr-int/lit8 v5, v19, 0x3

    .line 624
    .line 625
    aget-wide v6, v3, v5

    .line 626
    .line 627
    and-int/lit8 v8, v19, 0x7

    .line 628
    .line 629
    shl-int/lit8 v8, v8, 0x3

    .line 630
    .line 631
    shr-long v9, v6, v8

    .line 632
    .line 633
    and-long v9, v9, v29

    .line 634
    .line 635
    cmp-long v9, v9, v23

    .line 636
    .line 637
    if-nez v9, :cond_e

    .line 638
    .line 639
    move/from16 v11, v18

    .line 640
    .line 641
    goto :goto_b

    .line 642
    :cond_e
    move/from16 v11, v17

    .line 643
    .line 644
    :goto_b
    sub-int/2addr v2, v11

    .line 645
    iput v2, v4, Lp3;->e:I

    .line 646
    .line 647
    iget v2, v4, Lp3;->c:I

    .line 648
    .line 649
    shl-long v12, v29, v8

    .line 650
    .line 651
    not-long v9, v12

    .line 652
    and-long/2addr v6, v9

    .line 653
    shl-long v8, v35, v8

    .line 654
    .line 655
    or-long/2addr v6, v8

    .line 656
    aput-wide v6, v3, v5

    .line 657
    .line 658
    add-int/lit8 v5, v19, -0x7

    .line 659
    .line 660
    and-int/2addr v5, v2

    .line 661
    and-int/lit8 v2, v2, 0x7

    .line 662
    .line 663
    add-int/2addr v5, v2

    .line 664
    shr-int/lit8 v5, v5, 0x3

    .line 665
    .line 666
    aput-wide v6, v3, v5

    .line 667
    .line 668
    :goto_c
    iget-object v2, v4, Lp3;->b:[I

    .line 669
    .line 670
    aput v15, v2, v19

    .line 671
    .line 672
    goto :goto_d

    .line 673
    :cond_f
    move/from16 v26, v11

    .line 674
    .line 675
    add-int/lit8 v12, v21, 0x8

    .line 676
    .line 677
    add-int/2addr v10, v12

    .line 678
    and-int/2addr v10, v9

    .line 679
    move/from16 v5, p0

    .line 680
    .line 681
    move/from16 v6, p2

    .line 682
    .line 683
    move/from16 v7, v22

    .line 684
    .line 685
    goto/16 :goto_0

    .line 686
    .line 687
    :cond_10
    :goto_d
    iget v2, v0, Lh6;->v:I

    .line 688
    .line 689
    const/4 v3, 0x0

    .line 690
    invoke-virtual {v0, v2, v3}, Lh6;->r(ILjava/lang/String;)Ld2;

    .line 691
    .line 692
    .line 693
    move-result-object v2

    .line 694
    if-eqz v2, :cond_12

    .line 695
    .line 696
    invoke-virtual {v0}, Lh6;->n()I

    .line 697
    .line 698
    .line 699
    invoke-virtual {v2}, Ld2;->b()Ld2;

    .line 700
    .line 701
    .line 702
    move-result-object v0

    .line 703
    new-instance v2, Ld2;

    .line 704
    .line 705
    invoke-direct {v2, v1}, Ld2;-><init>(I)V

    .line 706
    .line 707
    .line 708
    iget-object v1, v0, Ld2;->a:Ljava/util/ArrayList;

    .line 709
    .line 710
    if-nez v1, :cond_11

    .line 711
    .line 712
    new-instance v1, Ljava/util/ArrayList;

    .line 713
    .line 714
    invoke-direct {v1}, Ljava/util/ArrayList;-><init>()V

    .line 715
    .line 716
    .line 717
    :cond_11
    iput-object v1, v0, Ld2;->a:Ljava/util/ArrayList;

    .line 718
    .line 719
    invoke-virtual {v1, v2}, Ljava/util/ArrayList;->add(Ljava/lang/Object;)Z

    .line 720
    .line 721
    .line 722
    :cond_12
    return-void
.end method
