.class public final Lo3;
.super Ljava/lang/Object;
.source "r8-map-id-cfa12b1cfa6a89a702474cfdabc2d0b684279175217082a2835bd280ff9faaa4"


# instance fields
.field public a:[J

.field public b:[I

.field public c:[Ljava/lang/Object;

.field public d:I

.field public e:I

.field public f:I


# direct methods
.method public constructor <init>()V
    .registers 2

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 2
    .line 3
    .line 4
    sget-object v0, Ly5;->a:[J

    .line 5
    .line 6
    iput-object v0, p0, Lo3;->a:[J

    .line 7
    .line 8
    sget-object v0, Lk2;->a:[I

    .line 9
    .line 10
    iput-object v0, p0, Lo3;->b:[I

    .line 11
    .line 12
    sget-object v0, Lm7;->a:[Ljava/lang/Object;

    .line 13
    .line 14
    iput-object v0, p0, Lo3;->c:[Ljava/lang/Object;

    .line 15
    .line 16
    const/4 v0, 0x6

    .line 17
    invoke-static {v0}, Ly5;->f(I)I

    .line 18
    .line 19
    .line 20
    move-result v0

    .line 21
    invoke-virtual {p0, v0}, Lo3;->c(I)V

    .line 22
    .line 23
    .line 24
    return-void
.end method


# virtual methods
.method public final a(I)I
    .registers 11

    .line 1
    iget v0, p0, Lo3;->d:I

    .line 2
    .line 3
    and-int/2addr p1, v0

    .line 4
    const/4 v1, 0x0

    .line 5
    :goto_0
    iget-object v2, p0, Lo3;->a:[J

    .line 6
    .line 7
    shr-int/lit8 v3, p1, 0x3

    .line 8
    .line 9
    and-int/lit8 v4, p1, 0x7

    .line 10
    .line 11
    shl-int/lit8 v4, v4, 0x3

    .line 12
    .line 13
    aget-wide v5, v2, v3

    .line 14
    .line 15
    ushr-long/2addr v5, v4

    .line 16
    add-int/lit8 v3, v3, 0x1

    .line 17
    .line 18
    aget-wide v7, v2, v3

    .line 19
    .line 20
    rsub-int/lit8 v2, v4, 0x40

    .line 21
    .line 22
    shl-long/2addr v7, v2

    .line 23
    int-to-long v2, v4

    .line 24
    neg-long v2, v2

    .line 25
    const/16 v4, 0x3f

    .line 26
    .line 27
    shr-long/2addr v2, v4

    .line 28
    and-long/2addr v7, v2

    .line 29
    or-long/2addr v5, v7

    .line 30
    not-long v2, v5

    .line 31
    const/4 v4, 0x7

    .line 32
    shl-long/2addr v2, v4

    .line 33
    and-long/2addr v5, v2

    .line 34
    const-wide v2, -0x7f7f7f7f7f7f7f80L    # -2.937446524422997E-306

    .line 35
    .line 36
    .line 37
    .line 38
    .line 39
    and-long/2addr v5, v2

    .line 40
    const-wide/16 v2, 0x0

    .line 41
    .line 42
    cmp-long v2, v5, v2

    .line 43
    .line 44
    if-eqz v2, :cond_0

    .line 45
    .line 46
    invoke-static {v5, v6}, Ljava/lang/Long;->numberOfTrailingZeros(J)I

    .line 47
    .line 48
    .line 49
    move-result p0

    .line 50
    shr-int/lit8 p0, p0, 0x3

    .line 51
    .line 52
    add-int/2addr p1, p0

    .line 53
    and-int/2addr p1, v0

    .line 54
    return p1

    .line 55
    :cond_0
    add-int/lit8 v1, v1, 0x8

    .line 56
    .line 57
    add-int/2addr p1, v1

    .line 58
    and-int/2addr p1, v0

    .line 59
    goto :goto_0
.end method

.method public final b(I)Ljava/lang/Object;
    .registers 15

    .line 1
    invoke-static {p1}, Ljava/lang/Integer;->hashCode(I)I

    .line 2
    .line 3
    .line 4
    move-result v0

    .line 5
    const v1, -0x3361d2af    # -8.293031E7f

    .line 6
    .line 7
    .line 8
    mul-int/2addr v0, v1

    .line 9
    shl-int/lit8 v1, v0, 0x10

    .line 10
    .line 11
    xor-int/2addr v0, v1

    .line 12
    and-int/lit8 v1, v0, 0x7f

    .line 13
    .line 14
    iget v2, p0, Lo3;->d:I

    .line 15
    .line 16
    ushr-int/lit8 v0, v0, 0x7

    .line 17
    .line 18
    and-int/2addr v0, v2

    .line 19
    const/4 v3, 0x0

    .line 20
    :goto_0
    iget-object v4, p0, Lo3;->a:[J

    .line 21
    .line 22
    shr-int/lit8 v5, v0, 0x3

    .line 23
    .line 24
    and-int/lit8 v6, v0, 0x7

    .line 25
    .line 26
    shl-int/lit8 v6, v6, 0x3

    .line 27
    .line 28
    aget-wide v7, v4, v5

    .line 29
    .line 30
    ushr-long/2addr v7, v6

    .line 31
    add-int/lit8 v5, v5, 0x1

    .line 32
    .line 33
    aget-wide v9, v4, v5

    .line 34
    .line 35
    rsub-int/lit8 v4, v6, 0x40

    .line 36
    .line 37
    shl-long/2addr v9, v4

    .line 38
    int-to-long v4, v6

    .line 39
    neg-long v4, v4

    .line 40
    const/16 v6, 0x3f

    .line 41
    .line 42
    shr-long/2addr v4, v6

    .line 43
    and-long/2addr v9, v4

    .line 44
    or-long/2addr v7, v9

    .line 45
    int-to-long v4, v1

    .line 46
    const-wide v9, 0x101010101010101L

    .line 47
    .line 48
    .line 49
    .line 50
    .line 51
    mul-long/2addr v4, v9

    .line 52
    xor-long/2addr v4, v7

    .line 53
    sub-long v9, v4, v9

    .line 54
    .line 55
    not-long v4, v4

    .line 56
    and-long/2addr v9, v4

    .line 57
    const-wide v4, -0x7f7f7f7f7f7f7f80L    # -2.937446524422997E-306

    .line 58
    .line 59
    .line 60
    .line 61
    .line 62
    and-long/2addr v9, v4

    .line 63
    :goto_1
    const-wide/16 v11, 0x0

    .line 64
    .line 65
    cmp-long v6, v9, v11

    .line 66
    .line 67
    if-eqz v6, :cond_0

    .line 68
    .line 69
    invoke-static {v9, v10}, Ljava/lang/Long;->numberOfTrailingZeros(J)I

    .line 70
    .line 71
    .line 72
    move-result v6

    .line 73
    shr-int/lit8 v6, v6, 0x3

    .line 74
    .line 75
    add-int/2addr v6, v0

    .line 76
    and-int/2addr v6, v2

    .line 77
    iget-object v11, p0, Lo3;->b:[I

    .line 78
    .line 79
    aget v11, v11, v6

    .line 80
    .line 81
    if-eq v11, p1, :cond_1

    .line 82
    .line 83
    const-wide/16 v11, 0x1

    .line 84
    .line 85
    sub-long v11, v9, v11

    .line 86
    .line 87
    and-long/2addr v9, v11

    .line 88
    goto :goto_1

    .line 89
    :cond_0
    not-long v9, v7

    .line 90
    const/4 v6, 0x6

    .line 91
    shl-long/2addr v9, v6

    .line 92
    and-long/2addr v7, v9

    .line 93
    and-long/2addr v7, v4

    .line 94
    cmp-long v4, v7, v11

    .line 95
    .line 96
    if-eqz v4, :cond_3

    .line 97
    .line 98
    const/4 v6, -0x1

    .line 99
    :cond_1
    if-ltz v6, :cond_2

    .line 100
    .line 101
    iget-object p0, p0, Lo3;->c:[Ljava/lang/Object;

    .line 102
    .line 103
    aget-object p0, p0, v6

    .line 104
    .line 105
    return-object p0

    .line 106
    :cond_2
    const/4 p0, 0x0

    .line 107
    return-object p0

    .line 108
    :cond_3
    add-int/lit8 v3, v3, 0x8

    .line 109
    .line 110
    add-int/2addr v0, v3

    .line 111
    and-int/2addr v0, v2

    .line 112
    goto :goto_0
.end method

.method public final c(I)V
    .registers 11

    .line 1
    if-lez p1, :cond_0

    .line 2
    .line 3
    invoke-static {p1}, Ly5;->e(I)I

    .line 4
    .line 5
    .line 6
    move-result p1

    .line 7
    const/4 v0, 0x7

    .line 8
    invoke-static {v0, p1}, Ljava/lang/Math;->max(II)I

    .line 9
    .line 10
    .line 11
    move-result p1

    .line 12
    goto :goto_0

    .line 13
    :cond_0
    const/4 p1, 0x0

    .line 14
    :goto_0
    iput p1, p0, Lo3;->d:I

    .line 15
    .line 16
    if-nez p1, :cond_1

    .line 17
    .line 18
    sget-object v0, Ly5;->a:[J

    .line 19
    .line 20
    goto :goto_1

    .line 21
    :cond_1
    add-int/lit8 v0, p1, 0xf

    .line 22
    .line 23
    and-int/lit8 v0, v0, -0x8

    .line 24
    .line 25
    shr-int/lit8 v0, v0, 0x3

    .line 26
    .line 27
    new-array v0, v0, [J

    .line 28
    .line 29
    invoke-static {v0}, Li;->r([J)V

    .line 30
    .line 31
    .line 32
    :goto_1
    iput-object v0, p0, Lo3;->a:[J

    .line 33
    .line 34
    shr-int/lit8 v1, p1, 0x3

    .line 35
    .line 36
    and-int/lit8 v2, p1, 0x7

    .line 37
    .line 38
    shl-int/lit8 v2, v2, 0x3

    .line 39
    .line 40
    aget-wide v3, v0, v1

    .line 41
    .line 42
    const-wide/16 v5, 0xff

    .line 43
    .line 44
    shl-long/2addr v5, v2

    .line 45
    not-long v7, v5

    .line 46
    and-long/2addr v3, v7

    .line 47
    or-long/2addr v3, v5

    .line 48
    aput-wide v3, v0, v1

    .line 49
    .line 50
    iget v0, p0, Lo3;->d:I

    .line 51
    .line 52
    invoke-static {v0}, Ly5;->c(I)I

    .line 53
    .line 54
    .line 55
    move-result v0

    .line 56
    iget v1, p0, Lo3;->e:I

    .line 57
    .line 58
    sub-int/2addr v0, v1

    .line 59
    iput v0, p0, Lo3;->f:I

    .line 60
    .line 61
    new-array v0, p1, [I

    .line 62
    .line 63
    iput-object v0, p0, Lo3;->b:[I

    .line 64
    .line 65
    new-array p1, p1, [Ljava/lang/Object;

    .line 66
    .line 67
    iput-object p1, p0, Lo3;->c:[Ljava/lang/Object;

    .line 68
    .line 69
    return-void
.end method

.method public final d(ILjava/lang/Object;)V
    .registers 43

    .line 1
    move-object/from16 v0, p0

    .line 2
    .line 3
    move/from16 v1, p1

    .line 4
    .line 5
    invoke-static {v1}, Ljava/lang/Integer;->hashCode(I)I

    .line 6
    .line 7
    .line 8
    move-result v2

    .line 9
    const v3, -0x3361d2af    # -8.293031E7f

    .line 10
    .line 11
    .line 12
    mul-int/2addr v2, v3

    .line 13
    shl-int/lit8 v4, v2, 0x10

    .line 14
    .line 15
    xor-int/2addr v2, v4

    .line 16
    ushr-int/lit8 v4, v2, 0x7

    .line 17
    .line 18
    and-int/lit8 v2, v2, 0x7f

    .line 19
    .line 20
    iget v5, v0, Lo3;->d:I

    .line 21
    .line 22
    and-int v6, v4, v5

    .line 23
    .line 24
    const/4 v8, 0x0

    .line 25
    :goto_0
    iget-object v9, v0, Lo3;->a:[J

    .line 26
    .line 27
    shr-int/lit8 v10, v6, 0x3

    .line 28
    .line 29
    and-int/lit8 v11, v6, 0x7

    .line 30
    .line 31
    shl-int/lit8 v11, v11, 0x3

    .line 32
    .line 33
    aget-wide v12, v9, v10

    .line 34
    .line 35
    ushr-long/2addr v12, v11

    .line 36
    const/4 v14, 0x1

    .line 37
    add-int/2addr v10, v14

    .line 38
    aget-wide v15, v9, v10

    .line 39
    .line 40
    rsub-int/lit8 v9, v11, 0x40

    .line 41
    .line 42
    shl-long/2addr v15, v9

    .line 43
    int-to-long v9, v11

    .line 44
    neg-long v9, v9

    .line 45
    const/16 v11, 0x3f

    .line 46
    .line 47
    shr-long/2addr v9, v11

    .line 48
    and-long/2addr v15, v9

    .line 49
    or-long/2addr v12, v15

    .line 50
    int-to-long v9, v2

    .line 51
    const-wide v15, 0x101010101010101L

    .line 52
    .line 53
    .line 54
    .line 55
    .line 56
    mul-long v17, v9, v15

    .line 57
    .line 58
    move/from16 v19, v8

    .line 59
    .line 60
    const/4 v11, 0x0

    .line 61
    xor-long v7, v12, v17

    .line 62
    .line 63
    sub-long v15, v7, v15

    .line 64
    .line 65
    not-long v7, v7

    .line 66
    and-long/2addr v15, v7

    .line 67
    const-wide v7, -0x7f7f7f7f7f7f7f80L    # -2.937446524422997E-306

    .line 68
    .line 69
    .line 70
    .line 71
    .line 72
    and-long/2addr v15, v7

    .line 73
    :goto_1
    const-wide/16 v17, 0x0

    .line 74
    .line 75
    cmp-long v20, v15, v17

    .line 76
    .line 77
    if-eqz v20, :cond_0

    .line 78
    .line 79
    invoke-static/range {v15 .. v16}, Ljava/lang/Long;->numberOfTrailingZeros(J)I

    .line 80
    .line 81
    .line 82
    move-result v17

    .line 83
    shr-int/lit8 v17, v17, 0x3

    .line 84
    .line 85
    add-int v17, v6, v17

    .line 86
    .line 87
    and-int v17, v17, v5

    .line 88
    .line 89
    move/from16 v20, v3

    .line 90
    .line 91
    iget-object v3, v0, Lo3;->b:[I

    .line 92
    .line 93
    aget v3, v3, v17

    .line 94
    .line 95
    if-eq v3, v1, :cond_d

    .line 96
    .line 97
    const-wide/16 v17, 0x1

    .line 98
    .line 99
    sub-long v17, v15, v17

    .line 100
    .line 101
    and-long v15, v15, v17

    .line 102
    .line 103
    move/from16 v3, v20

    .line 104
    .line 105
    goto :goto_1

    .line 106
    :cond_0
    move/from16 v20, v3

    .line 107
    .line 108
    move-wide v15, v7

    .line 109
    not-long v7, v12

    .line 110
    const/4 v3, 0x6

    .line 111
    shl-long/2addr v7, v3

    .line 112
    and-long/2addr v12, v7

    .line 113
    and-long/2addr v12, v15

    .line 114
    cmp-long v3, v12, v17

    .line 115
    .line 116
    const/16 v7, 0x8

    .line 117
    .line 118
    if-eqz v3, :cond_e

    .line 119
    .line 120
    invoke-virtual {v0, v4}, Lo3;->a(I)I

    .line 121
    .line 122
    .line 123
    move-result v2

    .line 124
    iget v3, v0, Lo3;->f:I

    .line 125
    .line 126
    const-wide/16 v12, 0xff

    .line 127
    .line 128
    if-nez v3, :cond_b

    .line 129
    .line 130
    iget-object v3, v0, Lo3;->a:[J

    .line 131
    .line 132
    shr-int/lit8 v8, v2, 0x3

    .line 133
    .line 134
    aget-wide v15, v3, v8

    .line 135
    .line 136
    and-int/lit8 v3, v2, 0x7

    .line 137
    .line 138
    shl-int/lit8 v3, v3, 0x3

    .line 139
    .line 140
    shr-long/2addr v15, v3

    .line 141
    and-long/2addr v15, v12

    .line 142
    const-wide/16 v17, 0xfe

    .line 143
    .line 144
    cmp-long v3, v15, v17

    .line 145
    .line 146
    if-eqz v3, :cond_b

    .line 147
    .line 148
    iget v2, v0, Lo3;->d:I

    .line 149
    .line 150
    if-le v2, v7, :cond_8

    .line 151
    .line 152
    iget v3, v0, Lo3;->e:I

    .line 153
    .line 154
    const-wide/16 v15, 0x80

    .line 155
    .line 156
    int-to-long v5, v3

    .line 157
    const/4 v3, 0x5

    .line 158
    shl-long/2addr v5, v3

    .line 159
    int-to-long v2, v2

    .line 160
    const-wide/16 v21, 0x19

    .line 161
    .line 162
    mul-long v2, v2, v21

    .line 163
    .line 164
    invoke-static {v5, v6, v2, v3}, Ljava/lang/Long;->compareUnsigned(JJ)I

    .line 165
    .line 166
    .line 167
    move-result v2

    .line 168
    if-gtz v2, :cond_7

    .line 169
    .line 170
    iget-object v2, v0, Lo3;->a:[J

    .line 171
    .line 172
    iget v3, v0, Lo3;->d:I

    .line 173
    .line 174
    iget-object v5, v0, Lo3;->b:[I

    .line 175
    .line 176
    iget-object v6, v0, Lo3;->c:[Ljava/lang/Object;

    .line 177
    .line 178
    invoke-static {v2, v3}, Ly5;->a([JI)V

    .line 179
    .line 180
    .line 181
    move/from16 v21, v7

    .line 182
    .line 183
    move v7, v11

    .line 184
    move/from16 v22, v7

    .line 185
    .line 186
    const/4 v11, -0x1

    .line 187
    :goto_2
    if-eq v7, v3, :cond_6

    .line 188
    .line 189
    shr-int/lit8 v19, v7, 0x3

    .line 190
    .line 191
    aget-wide v23, v2, v19

    .line 192
    .line 193
    and-int/lit8 v25, v7, 0x7

    .line 194
    .line 195
    shl-int/lit8 v25, v25, 0x3

    .line 196
    .line 197
    shr-long v23, v23, v25

    .line 198
    .line 199
    and-long v23, v23, v12

    .line 200
    .line 201
    cmp-long v26, v23, v15

    .line 202
    .line 203
    if-nez v26, :cond_1

    .line 204
    .line 205
    add-int/lit8 v11, v7, 0x1

    .line 206
    .line 207
    move/from16 v39, v11

    .line 208
    .line 209
    move v11, v7

    .line 210
    move/from16 v7, v39

    .line 211
    .line 212
    goto :goto_2

    .line 213
    :cond_1
    cmp-long v23, v23, v17

    .line 214
    .line 215
    if-eqz v23, :cond_2

    .line 216
    .line 217
    add-int/lit8 v7, v7, 0x1

    .line 218
    .line 219
    goto :goto_2

    .line 220
    :cond_2
    aget v23, v5, v7

    .line 221
    .line 222
    invoke-static/range {v23 .. v23}, Ljava/lang/Integer;->hashCode(I)I

    .line 223
    .line 224
    .line 225
    move-result v23

    .line 226
    mul-int v23, v23, v20

    .line 227
    .line 228
    shl-int/lit8 v24, v23, 0x10

    .line 229
    .line 230
    xor-int v23, v23, v24

    .line 231
    .line 232
    move-wide/from16 v26, v12

    .line 233
    .line 234
    ushr-int/lit8 v12, v23, 0x7

    .line 235
    .line 236
    invoke-virtual {v0, v12}, Lo3;->a(I)I

    .line 237
    .line 238
    .line 239
    move-result v13

    .line 240
    and-int/2addr v12, v3

    .line 241
    sub-int v24, v13, v12

    .line 242
    .line 243
    and-int v24, v24, v3

    .line 244
    .line 245
    move/from16 v28, v14

    .line 246
    .line 247
    div-int/lit8 v14, v24, 0x8

    .line 248
    .line 249
    sub-int v12, v7, v12

    .line 250
    .line 251
    and-int/2addr v12, v3

    .line 252
    div-int/lit8 v12, v12, 0x8

    .line 253
    .line 254
    const-wide v29, 0xffffffffffffffL

    .line 255
    .line 256
    .line 257
    .line 258
    .line 259
    const-wide/high16 v31, -0x8000000000000000L

    .line 260
    .line 261
    if-ne v14, v12, :cond_3

    .line 262
    .line 263
    and-int/lit8 v12, v23, 0x7f

    .line 264
    .line 265
    int-to-long v12, v12

    .line 266
    aget-wide v23, v2, v19

    .line 267
    .line 268
    move-wide/from16 v33, v9

    .line 269
    .line 270
    shl-long v8, v26, v25

    .line 271
    .line 272
    not-long v8, v8

    .line 273
    and-long v23, v23, v8

    .line 274
    .line 275
    shl-long v12, v12, v25

    .line 276
    .line 277
    or-long v23, v23, v12

    .line 278
    .line 279
    aput-wide v23, v2, v19

    .line 280
    .line 281
    array-length v8, v2

    .line 282
    add-int/lit8 v8, v8, -0x1

    .line 283
    .line 284
    aget-wide v12, v2, v22

    .line 285
    .line 286
    and-long v12, v12, v29

    .line 287
    .line 288
    or-long v12, v12, v31

    .line 289
    .line 290
    aput-wide v12, v2, v8

    .line 291
    .line 292
    add-int/lit8 v7, v7, 0x1

    .line 293
    .line 294
    :goto_3
    move-wide/from16 v12, v26

    .line 295
    .line 296
    move/from16 v14, v28

    .line 297
    .line 298
    move-wide/from16 v9, v33

    .line 299
    .line 300
    goto :goto_2

    .line 301
    :cond_3
    move-wide/from16 v33, v9

    .line 302
    .line 303
    shr-int/lit8 v8, v13, 0x3

    .line 304
    .line 305
    aget-wide v35, v2, v8

    .line 306
    .line 307
    and-int/lit8 v9, v13, 0x7

    .line 308
    .line 309
    shl-int/lit8 v9, v9, 0x3

    .line 310
    .line 311
    shr-long v37, v35, v9

    .line 312
    .line 313
    and-long v37, v37, v26

    .line 314
    .line 315
    cmp-long v12, v37, v15

    .line 316
    .line 317
    if-nez v12, :cond_4

    .line 318
    .line 319
    and-int/lit8 v11, v23, 0x7f

    .line 320
    .line 321
    int-to-long v11, v11

    .line 322
    move-wide/from16 v23, v11

    .line 323
    .line 324
    shl-long v10, v26, v9

    .line 325
    .line 326
    not-long v10, v10

    .line 327
    and-long v35, v35, v10

    .line 328
    .line 329
    shl-long v11, v23, v9

    .line 330
    .line 331
    or-long v35, v35, v11

    .line 332
    .line 333
    aput-wide v35, v2, v8

    .line 334
    .line 335
    aget-wide v8, v2, v19

    .line 336
    .line 337
    shl-long v10, v26, v25

    .line 338
    .line 339
    not-long v10, v10

    .line 340
    and-long/2addr v8, v10

    .line 341
    shl-long v10, v15, v25

    .line 342
    .line 343
    or-long/2addr v8, v10

    .line 344
    aput-wide v8, v2, v19

    .line 345
    .line 346
    aget v8, v5, v7

    .line 347
    .line 348
    aput v8, v5, v13

    .line 349
    .line 350
    aput v22, v5, v7

    .line 351
    .line 352
    aget-object v8, v6, v7

    .line 353
    .line 354
    aput-object v8, v6, v13

    .line 355
    .line 356
    const/4 v8, 0x0

    .line 357
    aput-object v8, v6, v7

    .line 358
    .line 359
    move v11, v7

    .line 360
    move-wide/from16 v23, v15

    .line 361
    .line 362
    goto :goto_4

    .line 363
    :cond_4
    and-int/lit8 v10, v23, 0x7f

    .line 364
    .line 365
    move-wide/from16 v23, v15

    .line 366
    .line 367
    int-to-long v14, v10

    .line 368
    move v10, v13

    .line 369
    shl-long v12, v26, v9

    .line 370
    .line 371
    not-long v12, v12

    .line 372
    and-long v35, v35, v12

    .line 373
    .line 374
    shl-long/2addr v14, v9

    .line 375
    or-long v35, v35, v14

    .line 376
    .line 377
    aput-wide v35, v2, v8

    .line 378
    .line 379
    const/4 v14, -0x1

    .line 380
    if-ne v11, v14, :cond_5

    .line 381
    .line 382
    add-int/lit8 v8, v7, 0x1

    .line 383
    .line 384
    invoke-static {v2, v8, v3}, Ly5;->b([JII)I

    .line 385
    .line 386
    .line 387
    move-result v11

    .line 388
    :cond_5
    aget v8, v5, v10

    .line 389
    .line 390
    aput v8, v5, v11

    .line 391
    .line 392
    aget v8, v5, v7

    .line 393
    .line 394
    aput v8, v5, v10

    .line 395
    .line 396
    aget v8, v5, v11

    .line 397
    .line 398
    aput v8, v5, v7

    .line 399
    .line 400
    aget-object v8, v6, v10

    .line 401
    .line 402
    aput-object v8, v6, v11

    .line 403
    .line 404
    aget-object v8, v6, v7

    .line 405
    .line 406
    aput-object v8, v6, v10

    .line 407
    .line 408
    aget-object v8, v6, v11

    .line 409
    .line 410
    aput-object v8, v6, v7

    .line 411
    .line 412
    add-int/lit8 v7, v7, -0x1

    .line 413
    .line 414
    :goto_4
    array-length v8, v2

    .line 415
    add-int/lit8 v8, v8, -0x1

    .line 416
    .line 417
    aget-wide v9, v2, v22

    .line 418
    .line 419
    and-long v9, v9, v29

    .line 420
    .line 421
    or-long v9, v9, v31

    .line 422
    .line 423
    aput-wide v9, v2, v8

    .line 424
    .line 425
    add-int/lit8 v7, v7, 0x1

    .line 426
    .line 427
    move-wide/from16 v15, v23

    .line 428
    .line 429
    goto/16 :goto_3

    .line 430
    .line 431
    :cond_6
    move-wide/from16 v33, v9

    .line 432
    .line 433
    move-wide/from16 v26, v12

    .line 434
    .line 435
    move/from16 v28, v14

    .line 436
    .line 437
    move-wide/from16 v23, v15

    .line 438
    .line 439
    iget v2, v0, Lo3;->d:I

    .line 440
    .line 441
    invoke-static {v2}, Ly5;->c(I)I

    .line 442
    .line 443
    .line 444
    move-result v2

    .line 445
    iget v3, v0, Lo3;->e:I

    .line 446
    .line 447
    sub-int/2addr v2, v3

    .line 448
    iput v2, v0, Lo3;->f:I

    .line 449
    .line 450
    goto/16 :goto_9

    .line 451
    .line 452
    :cond_7
    move-wide/from16 v23, v15

    .line 453
    .line 454
    :goto_5
    move-wide/from16 v33, v9

    .line 455
    .line 456
    move/from16 v22, v11

    .line 457
    .line 458
    move-wide/from16 v26, v12

    .line 459
    .line 460
    move/from16 v28, v14

    .line 461
    .line 462
    goto :goto_6

    .line 463
    :cond_8
    const-wide/16 v23, 0x80

    .line 464
    .line 465
    goto :goto_5

    .line 466
    :goto_6
    iget v2, v0, Lo3;->d:I

    .line 467
    .line 468
    invoke-static {v2}, Ly5;->d(I)I

    .line 469
    .line 470
    .line 471
    move-result v2

    .line 472
    iget-object v3, v0, Lo3;->a:[J

    .line 473
    .line 474
    iget-object v5, v0, Lo3;->b:[I

    .line 475
    .line 476
    iget-object v6, v0, Lo3;->c:[Ljava/lang/Object;

    .line 477
    .line 478
    iget v7, v0, Lo3;->d:I

    .line 479
    .line 480
    invoke-virtual {v0, v2}, Lo3;->c(I)V

    .line 481
    .line 482
    .line 483
    iget-object v2, v0, Lo3;->a:[J

    .line 484
    .line 485
    iget-object v8, v0, Lo3;->b:[I

    .line 486
    .line 487
    iget-object v9, v0, Lo3;->c:[Ljava/lang/Object;

    .line 488
    .line 489
    iget v10, v0, Lo3;->d:I

    .line 490
    .line 491
    move/from16 v11, v22

    .line 492
    .line 493
    :goto_7
    if-ge v11, v7, :cond_a

    .line 494
    .line 495
    shr-int/lit8 v12, v11, 0x3

    .line 496
    .line 497
    aget-wide v12, v3, v12

    .line 498
    .line 499
    and-int/lit8 v14, v11, 0x7

    .line 500
    .line 501
    shl-int/lit8 v14, v14, 0x3

    .line 502
    .line 503
    shr-long/2addr v12, v14

    .line 504
    and-long v12, v12, v26

    .line 505
    .line 506
    cmp-long v12, v12, v23

    .line 507
    .line 508
    if-gez v12, :cond_9

    .line 509
    .line 510
    aget v12, v5, v11

    .line 511
    .line 512
    invoke-static {v12}, Ljava/lang/Integer;->hashCode(I)I

    .line 513
    .line 514
    .line 515
    move-result v13

    .line 516
    mul-int v13, v13, v20

    .line 517
    .line 518
    shl-int/lit8 v14, v13, 0x10

    .line 519
    .line 520
    xor-int/2addr v13, v14

    .line 521
    ushr-int/lit8 v14, v13, 0x7

    .line 522
    .line 523
    invoke-virtual {v0, v14}, Lo3;->a(I)I

    .line 524
    .line 525
    .line 526
    move-result v14

    .line 527
    and-int/lit8 v13, v13, 0x7f

    .line 528
    .line 529
    move-object v15, v2

    .line 530
    int-to-long v1, v13

    .line 531
    shr-int/lit8 v13, v14, 0x3

    .line 532
    .line 533
    and-int/lit8 v16, v14, 0x7

    .line 534
    .line 535
    shl-int/lit8 v16, v16, 0x3

    .line 536
    .line 537
    aget-wide v17, v15, v13

    .line 538
    .line 539
    move-wide/from16 v29, v1

    .line 540
    .line 541
    shl-long v1, v26, v16

    .line 542
    .line 543
    not-long v1, v1

    .line 544
    and-long v17, v17, v1

    .line 545
    .line 546
    shl-long v1, v29, v16

    .line 547
    .line 548
    or-long v17, v17, v1

    .line 549
    .line 550
    aput-wide v17, v15, v13

    .line 551
    .line 552
    add-int/lit8 v1, v14, -0x7

    .line 553
    .line 554
    and-int/2addr v1, v10

    .line 555
    and-int/lit8 v2, v10, 0x7

    .line 556
    .line 557
    add-int/2addr v1, v2

    .line 558
    shr-int/lit8 v1, v1, 0x3

    .line 559
    .line 560
    aput-wide v17, v15, v1

    .line 561
    .line 562
    aput v12, v8, v14

    .line 563
    .line 564
    aget-object v1, v6, v11

    .line 565
    .line 566
    aput-object v1, v9, v14

    .line 567
    .line 568
    goto :goto_8

    .line 569
    :cond_9
    move-object v15, v2

    .line 570
    :goto_8
    add-int/lit8 v11, v11, 0x1

    .line 571
    .line 572
    move-object v2, v15

    .line 573
    goto :goto_7

    .line 574
    :cond_a
    :goto_9
    invoke-virtual {v0, v4}, Lo3;->a(I)I

    .line 575
    .line 576
    .line 577
    move-result v1

    .line 578
    move/from16 v17, v1

    .line 579
    .line 580
    goto :goto_a

    .line 581
    :cond_b
    move-wide/from16 v33, v9

    .line 582
    .line 583
    move/from16 v22, v11

    .line 584
    .line 585
    move-wide/from16 v26, v12

    .line 586
    .line 587
    move/from16 v28, v14

    .line 588
    .line 589
    const-wide/16 v23, 0x80

    .line 590
    .line 591
    move/from16 v17, v2

    .line 592
    .line 593
    :goto_a
    iget v1, v0, Lo3;->e:I

    .line 594
    .line 595
    add-int/lit8 v1, v1, 0x1

    .line 596
    .line 597
    iput v1, v0, Lo3;->e:I

    .line 598
    .line 599
    iget v1, v0, Lo3;->f:I

    .line 600
    .line 601
    iget-object v2, v0, Lo3;->a:[J

    .line 602
    .line 603
    shr-int/lit8 v3, v17, 0x3

    .line 604
    .line 605
    aget-wide v4, v2, v3

    .line 606
    .line 607
    and-int/lit8 v6, v17, 0x7

    .line 608
    .line 609
    shl-int/lit8 v6, v6, 0x3

    .line 610
    .line 611
    shr-long v7, v4, v6

    .line 612
    .line 613
    and-long v7, v7, v26

    .line 614
    .line 615
    cmp-long v7, v7, v23

    .line 616
    .line 617
    if-nez v7, :cond_c

    .line 618
    .line 619
    move/from16 v7, v28

    .line 620
    .line 621
    goto :goto_b

    .line 622
    :cond_c
    move/from16 v7, v22

    .line 623
    .line 624
    :goto_b
    sub-int/2addr v1, v7

    .line 625
    iput v1, v0, Lo3;->f:I

    .line 626
    .line 627
    iget v1, v0, Lo3;->d:I

    .line 628
    .line 629
    shl-long v12, v26, v6

    .line 630
    .line 631
    not-long v7, v12

    .line 632
    and-long/2addr v4, v7

    .line 633
    shl-long v9, v33, v6

    .line 634
    .line 635
    or-long/2addr v4, v9

    .line 636
    aput-wide v4, v2, v3

    .line 637
    .line 638
    add-int/lit8 v3, v17, -0x7

    .line 639
    .line 640
    and-int/2addr v3, v1

    .line 641
    and-int/lit8 v1, v1, 0x7

    .line 642
    .line 643
    add-int/2addr v3, v1

    .line 644
    shr-int/lit8 v3, v3, 0x3

    .line 645
    .line 646
    aput-wide v4, v2, v3

    .line 647
    .line 648
    :cond_d
    iget-object v1, v0, Lo3;->b:[I

    .line 649
    .line 650
    aput p1, v1, v17

    .line 651
    .line 652
    iget-object v0, v0, Lo3;->c:[Ljava/lang/Object;

    .line 653
    .line 654
    aput-object p2, v0, v17

    .line 655
    .line 656
    return-void

    .line 657
    :cond_e
    move/from16 v21, v7

    .line 658
    .line 659
    add-int/lit8 v8, v19, 0x8

    .line 660
    .line 661
    add-int/2addr v6, v8

    .line 662
    and-int/2addr v6, v5

    .line 663
    move/from16 v1, p1

    .line 664
    .line 665
    move/from16 v3, v20

    .line 666
    .line 667
    goto/16 :goto_0
.end method

.method public final equals(Ljava/lang/Object;)Z
    .registers 29

    .line 1
    move-object/from16 v0, p0

    .line 2
    .line 3
    move-object/from16 v1, p1

    .line 4
    .line 5
    const/4 v2, 0x1

    .line 6
    if-ne v1, v0, :cond_0

    .line 7
    .line 8
    return v2

    .line 9
    :cond_0
    instance-of v3, v1, Lo3;

    .line 10
    .line 11
    const/4 v4, 0x0

    .line 12
    if-nez v3, :cond_1

    .line 13
    .line 14
    return v4

    .line 15
    :cond_1
    check-cast v1, Lo3;

    .line 16
    .line 17
    iget v3, v1, Lo3;->e:I

    .line 18
    .line 19
    iget v5, v0, Lo3;->e:I

    .line 20
    .line 21
    if-eq v3, v5, :cond_2

    .line 22
    .line 23
    return v4

    .line 24
    :cond_2
    iget-object v3, v0, Lo3;->b:[I

    .line 25
    .line 26
    iget-object v5, v0, Lo3;->c:[Ljava/lang/Object;

    .line 27
    .line 28
    iget-object v0, v0, Lo3;->a:[J

    .line 29
    .line 30
    array-length v6, v0

    .line 31
    add-int/lit8 v6, v6, -0x2

    .line 32
    .line 33
    if-ltz v6, :cond_c

    .line 34
    .line 35
    move v7, v4

    .line 36
    :goto_0
    aget-wide v8, v0, v7

    .line 37
    .line 38
    not-long v10, v8

    .line 39
    const/4 v12, 0x7

    .line 40
    shl-long/2addr v10, v12

    .line 41
    and-long/2addr v10, v8

    .line 42
    const-wide v13, -0x7f7f7f7f7f7f7f80L    # -2.937446524422997E-306

    .line 43
    .line 44
    .line 45
    .line 46
    .line 47
    and-long/2addr v10, v13

    .line 48
    cmp-long v10, v10, v13

    .line 49
    .line 50
    if-eqz v10, :cond_b

    .line 51
    .line 52
    sub-int v10, v7, v6

    .line 53
    .line 54
    not-int v10, v10

    .line 55
    ushr-int/lit8 v10, v10, 0x1f

    .line 56
    .line 57
    const/16 v11, 0x8

    .line 58
    .line 59
    rsub-int/lit8 v10, v10, 0x8

    .line 60
    .line 61
    move v15, v4

    .line 62
    :goto_1
    if-ge v15, v10, :cond_a

    .line 63
    .line 64
    const-wide/16 v16, 0xff

    .line 65
    .line 66
    and-long v16, v8, v16

    .line 67
    .line 68
    const-wide/16 v18, 0x80

    .line 69
    .line 70
    cmp-long v16, v16, v18

    .line 71
    .line 72
    if-gez v16, :cond_8

    .line 73
    .line 74
    shl-int/lit8 v16, v7, 0x3

    .line 75
    .line 76
    add-int v16, v16, v15

    .line 77
    .line 78
    move/from16 v17, v2

    .line 79
    .line 80
    aget v2, v3, v16

    .line 81
    .line 82
    move/from16 v18, v4

    .line 83
    .line 84
    aget-object v4, v5, v16

    .line 85
    .line 86
    if-nez v4, :cond_7

    .line 87
    .line 88
    invoke-virtual {v1, v2}, Lo3;->b(I)Ljava/lang/Object;

    .line 89
    .line 90
    .line 91
    move-result-object v4

    .line 92
    if-nez v4, :cond_6

    .line 93
    .line 94
    invoke-static {v2}, Ljava/lang/Integer;->hashCode(I)I

    .line 95
    .line 96
    .line 97
    move-result v4

    .line 98
    const v16, -0x3361d2af    # -8.293031E7f

    .line 99
    .line 100
    .line 101
    mul-int v4, v4, v16

    .line 102
    .line 103
    shl-int/lit8 v16, v4, 0x10

    .line 104
    .line 105
    xor-int v4, v4, v16

    .line 106
    .line 107
    move/from16 p0, v12

    .line 108
    .line 109
    and-int/lit8 v12, v4, 0x7f

    .line 110
    .line 111
    move-wide/from16 v19, v13

    .line 112
    .line 113
    iget v13, v1, Lo3;->d:I

    .line 114
    .line 115
    ushr-int/lit8 v4, v4, 0x7

    .line 116
    .line 117
    and-int/2addr v4, v13

    .line 118
    move/from16 p1, v11

    .line 119
    .line 120
    move/from16 v14, v18

    .line 121
    .line 122
    :goto_2
    iget-object v11, v1, Lo3;->a:[J

    .line 123
    .line 124
    shr-int/lit8 v16, v4, 0x3

    .line 125
    .line 126
    and-int/lit8 v21, v4, 0x7

    .line 127
    .line 128
    move-object/from16 v22, v0

    .line 129
    .line 130
    shl-int/lit8 v0, v21, 0x3

    .line 131
    .line 132
    aget-wide v23, v11, v16

    .line 133
    .line 134
    ushr-long v23, v23, v0

    .line 135
    .line 136
    add-int/lit8 v16, v16, 0x1

    .line 137
    .line 138
    aget-wide v25, v11, v16

    .line 139
    .line 140
    rsub-int/lit8 v11, v0, 0x40

    .line 141
    .line 142
    shl-long v25, v25, v11

    .line 143
    .line 144
    move-object v11, v3

    .line 145
    move/from16 v16, v4

    .line 146
    .line 147
    int-to-long v3, v0

    .line 148
    neg-long v3, v3

    .line 149
    const/16 v0, 0x3f

    .line 150
    .line 151
    shr-long/2addr v3, v0

    .line 152
    and-long v25, v25, v3

    .line 153
    .line 154
    or-long v3, v23, v25

    .line 155
    .line 156
    move-wide/from16 v23, v8

    .line 157
    .line 158
    int-to-long v8, v12

    .line 159
    const-wide v25, 0x101010101010101L

    .line 160
    .line 161
    .line 162
    .line 163
    .line 164
    mul-long v8, v8, v25

    .line 165
    .line 166
    xor-long/2addr v8, v3

    .line 167
    sub-long v25, v8, v25

    .line 168
    .line 169
    not-long v8, v8

    .line 170
    and-long v25, v25, v8

    .line 171
    .line 172
    and-long v25, v25, v19

    .line 173
    .line 174
    :goto_3
    const-wide/16 v8, 0x0

    .line 175
    .line 176
    cmp-long v0, v25, v8

    .line 177
    .line 178
    if-eqz v0, :cond_3

    .line 179
    .line 180
    invoke-static/range {v25 .. v26}, Ljava/lang/Long;->numberOfTrailingZeros(J)I

    .line 181
    .line 182
    .line 183
    move-result v0

    .line 184
    shr-int/lit8 v0, v0, 0x3

    .line 185
    .line 186
    add-int v0, v16, v0

    .line 187
    .line 188
    and-int/2addr v0, v13

    .line 189
    iget-object v8, v1, Lo3;->b:[I

    .line 190
    .line 191
    aget v8, v8, v0

    .line 192
    .line 193
    if-eq v8, v2, :cond_4

    .line 194
    .line 195
    const-wide/16 v8, 0x1

    .line 196
    .line 197
    sub-long v8, v25, v8

    .line 198
    .line 199
    and-long v25, v25, v8

    .line 200
    .line 201
    goto :goto_3

    .line 202
    :cond_3
    move-wide/from16 v25, v8

    .line 203
    .line 204
    not-long v8, v3

    .line 205
    const/4 v0, 0x6

    .line 206
    shl-long/2addr v8, v0

    .line 207
    and-long/2addr v3, v8

    .line 208
    and-long v3, v3, v19

    .line 209
    .line 210
    cmp-long v0, v3, v25

    .line 211
    .line 212
    if-eqz v0, :cond_5

    .line 213
    .line 214
    const/4 v0, -0x1

    .line 215
    :cond_4
    if-ltz v0, :cond_6

    .line 216
    .line 217
    goto :goto_4

    .line 218
    :cond_5
    add-int/lit8 v14, v14, 0x8

    .line 219
    .line 220
    add-int v4, v16, v14

    .line 221
    .line 222
    and-int/2addr v4, v13

    .line 223
    move-object v3, v11

    .line 224
    move-object/from16 v0, v22

    .line 225
    .line 226
    move-wide/from16 v8, v23

    .line 227
    .line 228
    goto :goto_2

    .line 229
    :cond_6
    return v18

    .line 230
    :cond_7
    move-object/from16 v22, v0

    .line 231
    .line 232
    move-wide/from16 v23, v8

    .line 233
    .line 234
    move/from16 p1, v11

    .line 235
    .line 236
    move/from16 p0, v12

    .line 237
    .line 238
    move-wide/from16 v19, v13

    .line 239
    .line 240
    move-object v11, v3

    .line 241
    invoke-virtual {v1, v2}, Lo3;->b(I)Ljava/lang/Object;

    .line 242
    .line 243
    .line 244
    move-result-object v0

    .line 245
    invoke-virtual {v4, v0}, Ljava/lang/Object;->equals(Ljava/lang/Object;)Z

    .line 246
    .line 247
    .line 248
    move-result v0

    .line 249
    if-nez v0, :cond_9

    .line 250
    .line 251
    return v18

    .line 252
    :cond_8
    move-object/from16 v22, v0

    .line 253
    .line 254
    move/from16 v17, v2

    .line 255
    .line 256
    move/from16 v18, v4

    .line 257
    .line 258
    move-wide/from16 v23, v8

    .line 259
    .line 260
    move/from16 p1, v11

    .line 261
    .line 262
    move/from16 p0, v12

    .line 263
    .line 264
    move-wide/from16 v19, v13

    .line 265
    .line 266
    move-object v11, v3

    .line 267
    :cond_9
    :goto_4
    shr-long v8, v23, p1

    .line 268
    .line 269
    add-int/lit8 v15, v15, 0x1

    .line 270
    .line 271
    move/from16 v12, p0

    .line 272
    .line 273
    move-object v3, v11

    .line 274
    move/from16 v2, v17

    .line 275
    .line 276
    move/from16 v4, v18

    .line 277
    .line 278
    move-wide/from16 v13, v19

    .line 279
    .line 280
    move-object/from16 v0, v22

    .line 281
    .line 282
    move/from16 v11, p1

    .line 283
    .line 284
    goto/16 :goto_1

    .line 285
    .line 286
    :cond_a
    move-object/from16 v22, v0

    .line 287
    .line 288
    move/from16 v17, v2

    .line 289
    .line 290
    move/from16 v18, v4

    .line 291
    .line 292
    move v0, v11

    .line 293
    move-object v11, v3

    .line 294
    if-ne v10, v0, :cond_d

    .line 295
    .line 296
    goto :goto_5

    .line 297
    :cond_b
    move-object/from16 v22, v0

    .line 298
    .line 299
    move/from16 v17, v2

    .line 300
    .line 301
    move-object v11, v3

    .line 302
    move/from16 v18, v4

    .line 303
    .line 304
    :goto_5
    if-eq v7, v6, :cond_d

    .line 305
    .line 306
    add-int/lit8 v7, v7, 0x1

    .line 307
    .line 308
    move-object v3, v11

    .line 309
    move/from16 v2, v17

    .line 310
    .line 311
    move/from16 v4, v18

    .line 312
    .line 313
    move-object/from16 v0, v22

    .line 314
    .line 315
    goto/16 :goto_0

    .line 316
    .line 317
    :cond_c
    move/from16 v17, v2

    .line 318
    .line 319
    :cond_d
    return v17
.end method

.method public final hashCode()I
    .registers 16

    .line 1
    iget-object v0, p0, Lo3;->b:[I

    .line 2
    .line 3
    iget-object v1, p0, Lo3;->c:[Ljava/lang/Object;

    .line 4
    .line 5
    iget-object p0, p0, Lo3;->a:[J

    .line 6
    .line 7
    array-length v2, p0

    .line 8
    add-int/lit8 v2, v2, -0x2

    .line 9
    .line 10
    const/4 v3, 0x0

    .line 11
    if-ltz v2, :cond_5

    .line 12
    .line 13
    move v4, v3

    .line 14
    move v5, v4

    .line 15
    :goto_0
    aget-wide v6, p0, v4

    .line 16
    .line 17
    not-long v8, v6

    .line 18
    const/4 v10, 0x7

    .line 19
    shl-long/2addr v8, v10

    .line 20
    and-long/2addr v8, v6

    .line 21
    const-wide v10, -0x7f7f7f7f7f7f7f80L    # -2.937446524422997E-306

    .line 22
    .line 23
    .line 24
    .line 25
    .line 26
    and-long/2addr v8, v10

    .line 27
    cmp-long v8, v8, v10

    .line 28
    .line 29
    if-eqz v8, :cond_3

    .line 30
    .line 31
    sub-int v8, v4, v2

    .line 32
    .line 33
    not-int v8, v8

    .line 34
    ushr-int/lit8 v8, v8, 0x1f

    .line 35
    .line 36
    const/16 v9, 0x8

    .line 37
    .line 38
    rsub-int/lit8 v8, v8, 0x8

    .line 39
    .line 40
    move v10, v3

    .line 41
    :goto_1
    if-ge v10, v8, :cond_2

    .line 42
    .line 43
    const-wide/16 v11, 0xff

    .line 44
    .line 45
    and-long/2addr v11, v6

    .line 46
    const-wide/16 v13, 0x80

    .line 47
    .line 48
    cmp-long v11, v11, v13

    .line 49
    .line 50
    if-gez v11, :cond_1

    .line 51
    .line 52
    shl-int/lit8 v11, v4, 0x3

    .line 53
    .line 54
    add-int/2addr v11, v10

    .line 55
    aget v12, v0, v11

    .line 56
    .line 57
    aget-object v11, v1, v11

    .line 58
    .line 59
    invoke-static {v12}, Ljava/lang/Integer;->hashCode(I)I

    .line 60
    .line 61
    .line 62
    move-result v12

    .line 63
    if-eqz v11, :cond_0

    .line 64
    .line 65
    invoke-virtual {v11}, Ljava/lang/Object;->hashCode()I

    .line 66
    .line 67
    .line 68
    move-result v11

    .line 69
    goto :goto_2

    .line 70
    :cond_0
    move v11, v3

    .line 71
    :goto_2
    xor-int/2addr v12, v11

    .line 72
    add-int/2addr v5, v12

    .line 73
    :cond_1
    shr-long/2addr v6, v9

    .line 74
    add-int/lit8 v10, v10, 0x1

    .line 75
    .line 76
    goto :goto_1

    .line 77
    :cond_2
    if-eq v8, v9, :cond_3

    .line 78
    .line 79
    return v5

    .line 80
    :cond_3
    if-eq v4, v2, :cond_4

    .line 81
    .line 82
    add-int/lit8 v4, v4, 0x1

    .line 83
    .line 84
    goto :goto_0

    .line 85
    :cond_4
    return v5

    .line 86
    :cond_5
    return v3
.end method

.method public final toString()Ljava/lang/String;
    .registers 19

    .line 1
    move-object/from16 v0, p0

    .line 2
    .line 3
    iget v1, v0, Lo3;->e:I

    .line 4
    .line 5
    if-nez v1, :cond_0

    .line 6
    .line 7
    const-string v0, "{}"

    .line 8
    .line 9
    return-object v0

    .line 10
    :cond_0
    new-instance v1, Ljava/lang/StringBuilder;

    .line 11
    .line 12
    const-string v2, "{"

    .line 13
    .line 14
    invoke-direct {v1, v2}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 15
    .line 16
    .line 17
    iget-object v2, v0, Lo3;->b:[I

    .line 18
    .line 19
    iget-object v3, v0, Lo3;->c:[Ljava/lang/Object;

    .line 20
    .line 21
    iget-object v4, v0, Lo3;->a:[J

    .line 22
    .line 23
    array-length v5, v4

    .line 24
    add-int/lit8 v5, v5, -0x2

    .line 25
    .line 26
    if-ltz v5, :cond_5

    .line 27
    .line 28
    const/4 v6, 0x0

    .line 29
    move v7, v6

    .line 30
    move v8, v7

    .line 31
    :goto_0
    aget-wide v9, v4, v7

    .line 32
    .line 33
    not-long v11, v9

    .line 34
    const/4 v13, 0x7

    .line 35
    shl-long/2addr v11, v13

    .line 36
    and-long/2addr v11, v9

    .line 37
    const-wide v13, -0x7f7f7f7f7f7f7f80L    # -2.937446524422997E-306

    .line 38
    .line 39
    .line 40
    .line 41
    .line 42
    and-long/2addr v11, v13

    .line 43
    cmp-long v11, v11, v13

    .line 44
    .line 45
    if-eqz v11, :cond_4

    .line 46
    .line 47
    sub-int v11, v7, v5

    .line 48
    .line 49
    not-int v11, v11

    .line 50
    ushr-int/lit8 v11, v11, 0x1f

    .line 51
    .line 52
    const/16 v12, 0x8

    .line 53
    .line 54
    rsub-int/lit8 v11, v11, 0x8

    .line 55
    .line 56
    move v13, v6

    .line 57
    :goto_1
    if-ge v13, v11, :cond_3

    .line 58
    .line 59
    const-wide/16 v14, 0xff

    .line 60
    .line 61
    and-long/2addr v14, v9

    .line 62
    const-wide/16 v16, 0x80

    .line 63
    .line 64
    cmp-long v14, v14, v16

    .line 65
    .line 66
    if-gez v14, :cond_2

    .line 67
    .line 68
    shl-int/lit8 v14, v7, 0x3

    .line 69
    .line 70
    add-int/2addr v14, v13

    .line 71
    aget v15, v2, v14

    .line 72
    .line 73
    aget-object v14, v3, v14

    .line 74
    .line 75
    invoke-virtual {v1, v15}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 76
    .line 77
    .line 78
    const-string v15, "="

    .line 79
    .line 80
    invoke-virtual {v1, v15}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 81
    .line 82
    .line 83
    if-ne v14, v0, :cond_1

    .line 84
    .line 85
    const-string v14, "(this)"

    .line 86
    .line 87
    :cond_1
    invoke-virtual {v1, v14}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 88
    .line 89
    .line 90
    add-int/lit8 v8, v8, 0x1

    .line 91
    .line 92
    iget v14, v0, Lo3;->e:I

    .line 93
    .line 94
    if-ge v8, v14, :cond_2

    .line 95
    .line 96
    const-string v14, ", "

    .line 97
    .line 98
    invoke-virtual {v1, v14}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 99
    .line 100
    .line 101
    :cond_2
    shr-long/2addr v9, v12

    .line 102
    add-int/lit8 v13, v13, 0x1

    .line 103
    .line 104
    goto :goto_1

    .line 105
    :cond_3
    if-ne v11, v12, :cond_5

    .line 106
    .line 107
    :cond_4
    if-eq v7, v5, :cond_5

    .line 108
    .line 109
    add-int/lit8 v7, v7, 0x1

    .line 110
    .line 111
    goto :goto_0

    .line 112
    :cond_5
    const/16 v0, 0x7d

    .line 113
    .line 114
    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;

    .line 115
    .line 116
    .line 117
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 118
    .line 119
    .line 120
    move-result-object v0

    .line 121
    return-object v0
.end method
