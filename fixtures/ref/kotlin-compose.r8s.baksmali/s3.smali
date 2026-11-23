.class public final Ls3;
.super Ljava/lang/Object;
.source "r8-map-id-cfa12b1cfa6a89a702474cfdabc2d0b684279175217082a2835bd280ff9faaa4"


# instance fields
.field public a:[J

.field public b:[Ljava/lang/Object;

.field public c:[Ljava/lang/Object;

.field public d:I

.field public e:I

.field public f:I


# direct methods
.method public constructor <init>(I)V
    .registers 3

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 2
    .line 3
    .line 4
    sget-object v0, Ly5;->a:[J

    .line 5
    .line 6
    iput-object v0, p0, Ls3;->a:[J

    .line 7
    .line 8
    sget-object v0, Lm7;->a:[Ljava/lang/Object;

    .line 9
    .line 10
    iput-object v0, p0, Ls3;->b:[Ljava/lang/Object;

    .line 11
    .line 12
    iput-object v0, p0, Ls3;->c:[Ljava/lang/Object;

    .line 13
    .line 14
    if-ltz p1, :cond_0

    .line 15
    .line 16
    invoke-static {p1}, Ly5;->f(I)I

    .line 17
    .line 18
    .line 19
    move-result p1

    .line 20
    invoke-virtual {p0, p1}, Ls3;->e(I)V

    .line 21
    .line 22
    .line 23
    return-void

    .line 24
    :cond_0
    new-instance p0, Ljava/lang/IllegalArgumentException;

    .line 25
    .line 26
    const-string p1, "Capacity must be a positive value."

    .line 27
    .line 28
    invoke-direct {p0, p1}, Ljava/lang/IllegalArgumentException;-><init>(Ljava/lang/String;)V

    .line 29
    .line 30
    .line 31
    throw p0
.end method


# virtual methods
.method public final a(Ljava/lang/Object;)Z
    .registers 19

    .line 1
    move-object/from16 v0, p0

    .line 2
    .line 3
    move-object/from16 v1, p1

    .line 4
    .line 5
    const/4 v2, 0x0

    .line 6
    if-eqz v1, :cond_0

    .line 7
    .line 8
    invoke-virtual {v1}, Ljava/lang/Object;->hashCode()I

    .line 9
    .line 10
    .line 11
    move-result v3

    .line 12
    goto :goto_0

    .line 13
    :cond_0
    move v3, v2

    .line 14
    :goto_0
    const v4, -0x3361d2af    # -8.293031E7f

    .line 15
    .line 16
    .line 17
    mul-int/2addr v3, v4

    .line 18
    shl-int/lit8 v4, v3, 0x10

    .line 19
    .line 20
    xor-int/2addr v3, v4

    .line 21
    and-int/lit8 v4, v3, 0x7f

    .line 22
    .line 23
    iget v5, v0, Ls3;->d:I

    .line 24
    .line 25
    ushr-int/lit8 v3, v3, 0x7

    .line 26
    .line 27
    and-int/2addr v3, v5

    .line 28
    move v6, v2

    .line 29
    :goto_1
    iget-object v7, v0, Ls3;->a:[J

    .line 30
    .line 31
    shr-int/lit8 v8, v3, 0x3

    .line 32
    .line 33
    and-int/lit8 v9, v3, 0x7

    .line 34
    .line 35
    shl-int/lit8 v9, v9, 0x3

    .line 36
    .line 37
    aget-wide v10, v7, v8

    .line 38
    .line 39
    ushr-long/2addr v10, v9

    .line 40
    const/4 v12, 0x1

    .line 41
    add-int/2addr v8, v12

    .line 42
    aget-wide v13, v7, v8

    .line 43
    .line 44
    rsub-int/lit8 v7, v9, 0x40

    .line 45
    .line 46
    shl-long/2addr v13, v7

    .line 47
    int-to-long v7, v9

    .line 48
    neg-long v7, v7

    .line 49
    const/16 v9, 0x3f

    .line 50
    .line 51
    shr-long/2addr v7, v9

    .line 52
    and-long/2addr v13, v7

    .line 53
    or-long/2addr v10, v13

    .line 54
    int-to-long v7, v4

    .line 55
    const-wide v13, 0x101010101010101L

    .line 56
    .line 57
    .line 58
    .line 59
    .line 60
    mul-long/2addr v7, v13

    .line 61
    xor-long/2addr v7, v10

    .line 62
    sub-long v13, v7, v13

    .line 63
    .line 64
    not-long v7, v7

    .line 65
    and-long/2addr v13, v7

    .line 66
    const-wide v7, -0x7f7f7f7f7f7f7f80L    # -2.937446524422997E-306

    .line 67
    .line 68
    .line 69
    .line 70
    .line 71
    and-long/2addr v13, v7

    .line 72
    :goto_2
    const-wide/16 v15, 0x0

    .line 73
    .line 74
    cmp-long v9, v13, v15

    .line 75
    .line 76
    if-eqz v9, :cond_1

    .line 77
    .line 78
    invoke-static {v13, v14}, Ljava/lang/Long;->numberOfTrailingZeros(J)I

    .line 79
    .line 80
    .line 81
    move-result v9

    .line 82
    shr-int/lit8 v9, v9, 0x3

    .line 83
    .line 84
    add-int/2addr v9, v3

    .line 85
    and-int/2addr v9, v5

    .line 86
    iget-object v15, v0, Ls3;->b:[Ljava/lang/Object;

    .line 87
    .line 88
    aget-object v15, v15, v9

    .line 89
    .line 90
    invoke-static {v15, v1}, Lm2;->a(Ljava/lang/Object;Ljava/lang/Object;)Z

    .line 91
    .line 92
    .line 93
    move-result v15

    .line 94
    if-nez v15, :cond_2

    .line 95
    .line 96
    const-wide/16 v15, 0x1

    .line 97
    .line 98
    sub-long v15, v13, v15

    .line 99
    .line 100
    and-long/2addr v13, v15

    .line 101
    goto :goto_2

    .line 102
    :cond_1
    not-long v13, v10

    .line 103
    const/4 v9, 0x6

    .line 104
    shl-long/2addr v13, v9

    .line 105
    and-long/2addr v10, v13

    .line 106
    and-long/2addr v10, v7

    .line 107
    cmp-long v7, v10, v15

    .line 108
    .line 109
    if-eqz v7, :cond_4

    .line 110
    .line 111
    const/4 v9, -0x1

    .line 112
    :cond_2
    if-ltz v9, :cond_3

    .line 113
    .line 114
    return v12

    .line 115
    :cond_3
    return v2

    .line 116
    :cond_4
    add-int/lit8 v6, v6, 0x8

    .line 117
    .line 118
    add-int/2addr v3, v6

    .line 119
    and-int/2addr v3, v5

    .line 120
    goto :goto_1
.end method

.method public final b(I)I
    .registers 11

    .line 1
    iget v0, p0, Ls3;->d:I

    .line 2
    .line 3
    and-int/2addr p1, v0

    .line 4
    const/4 v1, 0x0

    .line 5
    :goto_0
    iget-object v2, p0, Ls3;->a:[J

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

.method public final c(Ljava/lang/Object;)I
    .registers 37

    .line 1
    move-object/from16 v0, p0

    .line 2
    .line 3
    move-object/from16 v1, p1

    .line 4
    .line 5
    if-eqz v1, :cond_0

    .line 6
    .line 7
    invoke-virtual {v1}, Ljava/lang/Object;->hashCode()I

    .line 8
    .line 9
    .line 10
    move-result v3

    .line 11
    goto :goto_0

    .line 12
    :cond_0
    const/4 v3, 0x0

    .line 13
    :goto_0
    const v4, -0x3361d2af    # -8.293031E7f

    .line 14
    .line 15
    .line 16
    mul-int/2addr v3, v4

    .line 17
    shl-int/lit8 v5, v3, 0x10

    .line 18
    .line 19
    xor-int/2addr v3, v5

    .line 20
    ushr-int/lit8 v5, v3, 0x7

    .line 21
    .line 22
    and-int/lit8 v3, v3, 0x7f

    .line 23
    .line 24
    iget v6, v0, Ls3;->d:I

    .line 25
    .line 26
    and-int v7, v5, v6

    .line 27
    .line 28
    const/4 v8, 0x0

    .line 29
    :goto_1
    iget-object v9, v0, Ls3;->a:[J

    .line 30
    .line 31
    shr-int/lit8 v10, v7, 0x3

    .line 32
    .line 33
    and-int/lit8 v11, v7, 0x7

    .line 34
    .line 35
    shl-int/lit8 v11, v11, 0x3

    .line 36
    .line 37
    aget-wide v12, v9, v10

    .line 38
    .line 39
    ushr-long/2addr v12, v11

    .line 40
    const/4 v14, 0x1

    .line 41
    add-int/2addr v10, v14

    .line 42
    aget-wide v15, v9, v10

    .line 43
    .line 44
    rsub-int/lit8 v9, v11, 0x40

    .line 45
    .line 46
    shl-long/2addr v15, v9

    .line 47
    int-to-long v9, v11

    .line 48
    neg-long v9, v9

    .line 49
    const/16 v11, 0x3f

    .line 50
    .line 51
    shr-long/2addr v9, v11

    .line 52
    and-long/2addr v15, v9

    .line 53
    or-long/2addr v12, v15

    .line 54
    int-to-long v9, v3

    .line 55
    const-wide v15, 0x101010101010101L

    .line 56
    .line 57
    .line 58
    .line 59
    .line 60
    mul-long v17, v9, v15

    .line 61
    .line 62
    move/from16 v19, v3

    .line 63
    .line 64
    const/4 v11, 0x0

    .line 65
    xor-long v2, v12, v17

    .line 66
    .line 67
    sub-long v15, v2, v15

    .line 68
    .line 69
    not-long v2, v2

    .line 70
    and-long/2addr v15, v2

    .line 71
    const-wide v2, -0x7f7f7f7f7f7f7f80L    # -2.937446524422997E-306

    .line 72
    .line 73
    .line 74
    .line 75
    .line 76
    and-long/2addr v15, v2

    .line 77
    :goto_2
    const-wide/16 v17, 0x0

    .line 78
    .line 79
    cmp-long v20, v15, v17

    .line 80
    .line 81
    if-eqz v20, :cond_2

    .line 82
    .line 83
    invoke-static/range {v15 .. v16}, Ljava/lang/Long;->numberOfTrailingZeros(J)I

    .line 84
    .line 85
    .line 86
    move-result v17

    .line 87
    shr-int/lit8 v17, v17, 0x3

    .line 88
    .line 89
    add-int v17, v7, v17

    .line 90
    .line 91
    and-int v17, v17, v6

    .line 92
    .line 93
    move-wide/from16 v20, v2

    .line 94
    .line 95
    iget-object v2, v0, Ls3;->b:[Ljava/lang/Object;

    .line 96
    .line 97
    aget-object v2, v2, v17

    .line 98
    .line 99
    invoke-static {v2, v1}, Lm2;->a(Ljava/lang/Object;Ljava/lang/Object;)Z

    .line 100
    .line 101
    .line 102
    move-result v2

    .line 103
    if-eqz v2, :cond_1

    .line 104
    .line 105
    return v17

    .line 106
    :cond_1
    const-wide/16 v2, 0x1

    .line 107
    .line 108
    sub-long v2, v15, v2

    .line 109
    .line 110
    and-long/2addr v15, v2

    .line 111
    move-wide/from16 v2, v20

    .line 112
    .line 113
    goto :goto_2

    .line 114
    :cond_2
    move-wide/from16 v20, v2

    .line 115
    .line 116
    not-long v2, v12

    .line 117
    const/4 v15, 0x6

    .line 118
    shl-long/2addr v2, v15

    .line 119
    and-long/2addr v12, v2

    .line 120
    and-long v12, v12, v20

    .line 121
    .line 122
    cmp-long v2, v12, v17

    .line 123
    .line 124
    const/16 v3, 0x8

    .line 125
    .line 126
    if-eqz v2, :cond_11

    .line 127
    .line 128
    invoke-virtual {v0, v5}, Ls3;->b(I)I

    .line 129
    .line 130
    .line 131
    move-result v1

    .line 132
    iget v2, v0, Ls3;->f:I

    .line 133
    .line 134
    const-wide/16 v12, 0xff

    .line 135
    .line 136
    if-nez v2, :cond_f

    .line 137
    .line 138
    iget-object v2, v0, Ls3;->a:[J

    .line 139
    .line 140
    shr-int/lit8 v8, v1, 0x3

    .line 141
    .line 142
    aget-wide v15, v2, v8

    .line 143
    .line 144
    and-int/lit8 v2, v1, 0x7

    .line 145
    .line 146
    shl-int/lit8 v2, v2, 0x3

    .line 147
    .line 148
    shr-long/2addr v15, v2

    .line 149
    and-long/2addr v15, v12

    .line 150
    const-wide/16 v17, 0xfe

    .line 151
    .line 152
    cmp-long v2, v15, v17

    .line 153
    .line 154
    if-eqz v2, :cond_f

    .line 155
    .line 156
    iget v1, v0, Ls3;->d:I

    .line 157
    .line 158
    if-le v1, v3, :cond_b

    .line 159
    .line 160
    iget v2, v0, Ls3;->e:I

    .line 161
    .line 162
    move/from16 v16, v3

    .line 163
    .line 164
    move v15, v4

    .line 165
    int-to-long v3, v2

    .line 166
    const/4 v2, 0x5

    .line 167
    shl-long/2addr v3, v2

    .line 168
    int-to-long v1, v1

    .line 169
    const-wide/16 v19, 0x19

    .line 170
    .line 171
    mul-long v1, v1, v19

    .line 172
    .line 173
    invoke-static {v3, v4, v1, v2}, Ljava/lang/Long;->compareUnsigned(JJ)I

    .line 174
    .line 175
    .line 176
    move-result v1

    .line 177
    if-gtz v1, :cond_a

    .line 178
    .line 179
    iget-object v1, v0, Ls3;->a:[J

    .line 180
    .line 181
    iget v2, v0, Ls3;->d:I

    .line 182
    .line 183
    iget-object v3, v0, Ls3;->b:[Ljava/lang/Object;

    .line 184
    .line 185
    iget-object v4, v0, Ls3;->c:[Ljava/lang/Object;

    .line 186
    .line 187
    invoke-static {v1, v2}, Ly5;->a([JI)V

    .line 188
    .line 189
    .line 190
    move v6, v11

    .line 191
    const/4 v7, -0x1

    .line 192
    const-wide/16 v19, 0x80

    .line 193
    .line 194
    :goto_3
    if-eq v6, v2, :cond_9

    .line 195
    .line 196
    shr-int/lit8 v21, v6, 0x3

    .line 197
    .line 198
    aget-wide v22, v1, v21

    .line 199
    .line 200
    and-int/lit8 v24, v6, 0x7

    .line 201
    .line 202
    shl-int/lit8 v24, v24, 0x3

    .line 203
    .line 204
    shr-long v22, v22, v24

    .line 205
    .line 206
    and-long v22, v22, v12

    .line 207
    .line 208
    cmp-long v25, v22, v19

    .line 209
    .line 210
    if-nez v25, :cond_3

    .line 211
    .line 212
    add-int/lit8 v7, v6, 0x1

    .line 213
    .line 214
    move/from16 v34, v7

    .line 215
    .line 216
    move v7, v6

    .line 217
    move/from16 v6, v34

    .line 218
    .line 219
    goto :goto_3

    .line 220
    :cond_3
    cmp-long v22, v22, v17

    .line 221
    .line 222
    if-eqz v22, :cond_4

    .line 223
    .line 224
    add-int/lit8 v6, v6, 0x1

    .line 225
    .line 226
    goto :goto_3

    .line 227
    :cond_4
    aget-object v22, v3, v6

    .line 228
    .line 229
    if-eqz v22, :cond_5

    .line 230
    .line 231
    invoke-virtual/range {v22 .. v22}, Ljava/lang/Object;->hashCode()I

    .line 232
    .line 233
    .line 234
    move-result v22

    .line 235
    goto :goto_4

    .line 236
    :cond_5
    move/from16 v22, v11

    .line 237
    .line 238
    :goto_4
    mul-int v22, v22, v15

    .line 239
    .line 240
    shl-int/lit8 v23, v22, 0x10

    .line 241
    .line 242
    xor-int v22, v22, v23

    .line 243
    .line 244
    move/from16 v23, v11

    .line 245
    .line 246
    ushr-int/lit8 v11, v22, 0x7

    .line 247
    .line 248
    invoke-virtual {v0, v11}, Ls3;->b(I)I

    .line 249
    .line 250
    .line 251
    move-result v25

    .line 252
    and-int/2addr v11, v2

    .line 253
    sub-int v26, v25, v11

    .line 254
    .line 255
    and-int v26, v26, v2

    .line 256
    .line 257
    move-wide/from16 v27, v12

    .line 258
    .line 259
    div-int/lit8 v12, v26, 0x8

    .line 260
    .line 261
    sub-int v11, v6, v11

    .line 262
    .line 263
    and-int/2addr v11, v2

    .line 264
    div-int/lit8 v11, v11, 0x8

    .line 265
    .line 266
    if-ne v12, v11, :cond_6

    .line 267
    .line 268
    and-int/lit8 v11, v22, 0x7f

    .line 269
    .line 270
    int-to-long v11, v11

    .line 271
    aget-wide v25, v1, v21

    .line 272
    .line 273
    move v13, v14

    .line 274
    move/from16 v29, v15

    .line 275
    .line 276
    shl-long v14, v27, v24

    .line 277
    .line 278
    not-long v14, v14

    .line 279
    and-long v25, v25, v14

    .line 280
    .line 281
    shl-long v11, v11, v24

    .line 282
    .line 283
    or-long v25, v25, v11

    .line 284
    .line 285
    aput-wide v25, v1, v21

    .line 286
    .line 287
    array-length v11, v1

    .line 288
    sub-int/2addr v11, v13

    .line 289
    aget-wide v14, v1, v23

    .line 290
    .line 291
    aput-wide v14, v1, v11

    .line 292
    .line 293
    add-int/lit8 v6, v6, 0x1

    .line 294
    .line 295
    move v14, v13

    .line 296
    move/from16 v11, v23

    .line 297
    .line 298
    move-wide/from16 v12, v27

    .line 299
    .line 300
    move/from16 v15, v29

    .line 301
    .line 302
    goto :goto_3

    .line 303
    :cond_6
    move v13, v14

    .line 304
    move/from16 v29, v15

    .line 305
    .line 306
    shr-int/lit8 v11, v25, 0x3

    .line 307
    .line 308
    aget-wide v14, v1, v11

    .line 309
    .line 310
    and-int/lit8 v12, v25, 0x7

    .line 311
    .line 312
    shl-int/lit8 v12, v12, 0x3

    .line 313
    .line 314
    shr-long v30, v14, v12

    .line 315
    .line 316
    and-long v30, v30, v27

    .line 317
    .line 318
    cmp-long v26, v30, v19

    .line 319
    .line 320
    if-nez v26, :cond_7

    .line 321
    .line 322
    and-int/lit8 v7, v22, 0x7f

    .line 323
    .line 324
    move/from16 p1, v13

    .line 325
    .line 326
    move-wide/from16 v30, v14

    .line 327
    .line 328
    int-to-long v13, v7

    .line 329
    move-wide/from16 v32, v9

    .line 330
    .line 331
    shl-long v8, v27, v12

    .line 332
    .line 333
    not-long v7, v8

    .line 334
    and-long v7, v30, v7

    .line 335
    .line 336
    shl-long/2addr v13, v12

    .line 337
    or-long/2addr v7, v13

    .line 338
    aput-wide v7, v1, v11

    .line 339
    .line 340
    aget-wide v7, v1, v21

    .line 341
    .line 342
    shl-long v12, v27, v24

    .line 343
    .line 344
    not-long v11, v12

    .line 345
    and-long/2addr v7, v11

    .line 346
    shl-long v11, v19, v24

    .line 347
    .line 348
    or-long/2addr v7, v11

    .line 349
    aput-wide v7, v1, v21

    .line 350
    .line 351
    aget-object v7, v3, v6

    .line 352
    .line 353
    aput-object v7, v3, v25

    .line 354
    .line 355
    const/4 v7, 0x0

    .line 356
    aput-object v7, v3, v6

    .line 357
    .line 358
    aget-object v8, v4, v6

    .line 359
    .line 360
    aput-object v8, v4, v25

    .line 361
    .line 362
    aput-object v7, v4, v6

    .line 363
    .line 364
    move v7, v6

    .line 365
    goto :goto_5

    .line 366
    :cond_7
    move-wide/from16 v32, v9

    .line 367
    .line 368
    move/from16 p1, v13

    .line 369
    .line 370
    move-wide/from16 v30, v14

    .line 371
    .line 372
    and-int/lit8 v8, v22, 0x7f

    .line 373
    .line 374
    int-to-long v8, v8

    .line 375
    shl-long v13, v27, v12

    .line 376
    .line 377
    not-long v13, v13

    .line 378
    and-long v14, v30, v13

    .line 379
    .line 380
    shl-long/2addr v8, v12

    .line 381
    or-long/2addr v14, v8

    .line 382
    aput-wide v14, v1, v11

    .line 383
    .line 384
    const/4 v10, -0x1

    .line 385
    if-ne v7, v10, :cond_8

    .line 386
    .line 387
    add-int/lit8 v7, v6, 0x1

    .line 388
    .line 389
    invoke-static {v1, v7, v2}, Ly5;->b([JII)I

    .line 390
    .line 391
    .line 392
    move-result v7

    .line 393
    :cond_8
    aget-object v8, v3, v25

    .line 394
    .line 395
    aput-object v8, v3, v7

    .line 396
    .line 397
    aget-object v8, v3, v6

    .line 398
    .line 399
    aput-object v8, v3, v25

    .line 400
    .line 401
    aget-object v8, v3, v7

    .line 402
    .line 403
    aput-object v8, v3, v6

    .line 404
    .line 405
    aget-object v8, v4, v25

    .line 406
    .line 407
    aput-object v8, v4, v7

    .line 408
    .line 409
    aget-object v8, v4, v6

    .line 410
    .line 411
    aput-object v8, v4, v25

    .line 412
    .line 413
    aget-object v8, v4, v7

    .line 414
    .line 415
    aput-object v8, v4, v6

    .line 416
    .line 417
    add-int/lit8 v6, v6, -0x1

    .line 418
    .line 419
    :goto_5
    array-length v8, v1

    .line 420
    add-int/lit8 v8, v8, -0x1

    .line 421
    .line 422
    aget-wide v11, v1, v23

    .line 423
    .line 424
    aput-wide v11, v1, v8

    .line 425
    .line 426
    add-int/lit8 v6, v6, 0x1

    .line 427
    .line 428
    move/from16 v14, p1

    .line 429
    .line 430
    move/from16 v11, v23

    .line 431
    .line 432
    move-wide/from16 v12, v27

    .line 433
    .line 434
    move/from16 v15, v29

    .line 435
    .line 436
    move-wide/from16 v9, v32

    .line 437
    .line 438
    goto/16 :goto_3

    .line 439
    .line 440
    :cond_9
    move-wide/from16 v32, v9

    .line 441
    .line 442
    move/from16 v23, v11

    .line 443
    .line 444
    move-wide/from16 v27, v12

    .line 445
    .line 446
    move/from16 p1, v14

    .line 447
    .line 448
    iget v1, v0, Ls3;->d:I

    .line 449
    .line 450
    invoke-static {v1}, Ly5;->c(I)I

    .line 451
    .line 452
    .line 453
    move-result v1

    .line 454
    iget v2, v0, Ls3;->e:I

    .line 455
    .line 456
    sub-int/2addr v1, v2

    .line 457
    iput v1, v0, Ls3;->f:I

    .line 458
    .line 459
    goto/16 :goto_b

    .line 460
    .line 461
    :cond_a
    move/from16 v29, v15

    .line 462
    .line 463
    :goto_6
    move-wide/from16 v32, v9

    .line 464
    .line 465
    move/from16 v23, v11

    .line 466
    .line 467
    move-wide/from16 v27, v12

    .line 468
    .line 469
    move/from16 p1, v14

    .line 470
    .line 471
    const-wide/16 v19, 0x80

    .line 472
    .line 473
    goto :goto_7

    .line 474
    :cond_b
    move/from16 v29, v4

    .line 475
    .line 476
    goto :goto_6

    .line 477
    :goto_7
    iget v1, v0, Ls3;->d:I

    .line 478
    .line 479
    invoke-static {v1}, Ly5;->d(I)I

    .line 480
    .line 481
    .line 482
    move-result v1

    .line 483
    iget-object v2, v0, Ls3;->a:[J

    .line 484
    .line 485
    iget-object v3, v0, Ls3;->b:[Ljava/lang/Object;

    .line 486
    .line 487
    iget-object v4, v0, Ls3;->c:[Ljava/lang/Object;

    .line 488
    .line 489
    iget v6, v0, Ls3;->d:I

    .line 490
    .line 491
    invoke-virtual {v0, v1}, Ls3;->e(I)V

    .line 492
    .line 493
    .line 494
    iget-object v1, v0, Ls3;->a:[J

    .line 495
    .line 496
    iget-object v7, v0, Ls3;->b:[Ljava/lang/Object;

    .line 497
    .line 498
    iget-object v8, v0, Ls3;->c:[Ljava/lang/Object;

    .line 499
    .line 500
    iget v9, v0, Ls3;->d:I

    .line 501
    .line 502
    move/from16 v10, v23

    .line 503
    .line 504
    :goto_8
    if-ge v10, v6, :cond_e

    .line 505
    .line 506
    shr-int/lit8 v11, v10, 0x3

    .line 507
    .line 508
    aget-wide v11, v2, v11

    .line 509
    .line 510
    and-int/lit8 v13, v10, 0x7

    .line 511
    .line 512
    shl-int/lit8 v13, v13, 0x3

    .line 513
    .line 514
    shr-long/2addr v11, v13

    .line 515
    and-long v11, v11, v27

    .line 516
    .line 517
    cmp-long v11, v11, v19

    .line 518
    .line 519
    if-gez v11, :cond_d

    .line 520
    .line 521
    aget-object v11, v3, v10

    .line 522
    .line 523
    if-eqz v11, :cond_c

    .line 524
    .line 525
    invoke-virtual {v11}, Ljava/lang/Object;->hashCode()I

    .line 526
    .line 527
    .line 528
    move-result v12

    .line 529
    goto :goto_9

    .line 530
    :cond_c
    move/from16 v12, v23

    .line 531
    .line 532
    :goto_9
    mul-int v12, v12, v29

    .line 533
    .line 534
    shl-int/lit8 v13, v12, 0x10

    .line 535
    .line 536
    xor-int/2addr v12, v13

    .line 537
    ushr-int/lit8 v13, v12, 0x7

    .line 538
    .line 539
    invoke-virtual {v0, v13}, Ls3;->b(I)I

    .line 540
    .line 541
    .line 542
    move-result v13

    .line 543
    and-int/lit8 v12, v12, 0x7f

    .line 544
    .line 545
    int-to-long v14, v12

    .line 546
    shr-int/lit8 v12, v13, 0x3

    .line 547
    .line 548
    and-int/lit8 v16, v13, 0x7

    .line 549
    .line 550
    shl-int/lit8 v16, v16, 0x3

    .line 551
    .line 552
    aget-wide v17, v1, v12

    .line 553
    .line 554
    move-object/from16 v22, v1

    .line 555
    .line 556
    move-object/from16 v21, v2

    .line 557
    .line 558
    shl-long v1, v27, v16

    .line 559
    .line 560
    not-long v1, v1

    .line 561
    and-long v17, v17, v1

    .line 562
    .line 563
    shl-long v14, v14, v16

    .line 564
    .line 565
    or-long v17, v17, v14

    .line 566
    .line 567
    aput-wide v17, v22, v12

    .line 568
    .line 569
    add-int/lit8 v1, v13, -0x7

    .line 570
    .line 571
    and-int/2addr v1, v9

    .line 572
    and-int/lit8 v2, v9, 0x7

    .line 573
    .line 574
    add-int/2addr v1, v2

    .line 575
    shr-int/lit8 v1, v1, 0x3

    .line 576
    .line 577
    aput-wide v17, v22, v1

    .line 578
    .line 579
    aput-object v11, v7, v13

    .line 580
    .line 581
    aget-object v1, v4, v10

    .line 582
    .line 583
    aput-object v1, v8, v13

    .line 584
    .line 585
    goto :goto_a

    .line 586
    :cond_d
    move-object/from16 v22, v1

    .line 587
    .line 588
    move-object/from16 v21, v2

    .line 589
    .line 590
    :goto_a
    add-int/lit8 v10, v10, 0x1

    .line 591
    .line 592
    move-object/from16 v2, v21

    .line 593
    .line 594
    move-object/from16 v1, v22

    .line 595
    .line 596
    goto :goto_8

    .line 597
    :cond_e
    :goto_b
    invoke-virtual {v0, v5}, Ls3;->b(I)I

    .line 598
    .line 599
    .line 600
    move-result v1

    .line 601
    goto :goto_c

    .line 602
    :cond_f
    move-wide/from16 v32, v9

    .line 603
    .line 604
    move/from16 v23, v11

    .line 605
    .line 606
    move-wide/from16 v27, v12

    .line 607
    .line 608
    move/from16 p1, v14

    .line 609
    .line 610
    const-wide/16 v19, 0x80

    .line 611
    .line 612
    :goto_c
    iget v2, v0, Ls3;->e:I

    .line 613
    .line 614
    add-int/lit8 v2, v2, 0x1

    .line 615
    .line 616
    iput v2, v0, Ls3;->e:I

    .line 617
    .line 618
    iget v2, v0, Ls3;->f:I

    .line 619
    .line 620
    iget-object v3, v0, Ls3;->a:[J

    .line 621
    .line 622
    shr-int/lit8 v4, v1, 0x3

    .line 623
    .line 624
    aget-wide v5, v3, v4

    .line 625
    .line 626
    and-int/lit8 v7, v1, 0x7

    .line 627
    .line 628
    shl-int/lit8 v7, v7, 0x3

    .line 629
    .line 630
    shr-long v8, v5, v7

    .line 631
    .line 632
    and-long v8, v8, v27

    .line 633
    .line 634
    cmp-long v8, v8, v19

    .line 635
    .line 636
    if-nez v8, :cond_10

    .line 637
    .line 638
    move/from16 v23, p1

    .line 639
    .line 640
    :cond_10
    sub-int v2, v2, v23

    .line 641
    .line 642
    iput v2, v0, Ls3;->f:I

    .line 643
    .line 644
    iget v0, v0, Ls3;->d:I

    .line 645
    .line 646
    shl-long v12, v27, v7

    .line 647
    .line 648
    not-long v8, v12

    .line 649
    and-long/2addr v5, v8

    .line 650
    shl-long v9, v32, v7

    .line 651
    .line 652
    or-long/2addr v5, v9

    .line 653
    aput-wide v5, v3, v4

    .line 654
    .line 655
    add-int/lit8 v2, v1, -0x7

    .line 656
    .line 657
    and-int/2addr v2, v0

    .line 658
    and-int/lit8 v0, v0, 0x7

    .line 659
    .line 660
    add-int/2addr v2, v0

    .line 661
    shr-int/lit8 v2, v2, 0x3

    .line 662
    .line 663
    aput-wide v5, v3, v2

    .line 664
    .line 665
    not-int v0, v1

    .line 666
    return v0

    .line 667
    :cond_11
    move/from16 v16, v3

    .line 668
    .line 669
    add-int/lit8 v8, v8, 0x8

    .line 670
    .line 671
    add-int/2addr v7, v8

    .line 672
    and-int/2addr v7, v6

    .line 673
    move/from16 v3, v19

    .line 674
    .line 675
    goto/16 :goto_1
.end method

.method public final d(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 15

    .line 1
    const/4 v0, 0x0

    .line 2
    if-eqz p1, :cond_0

    .line 3
    .line 4
    invoke-virtual {p1}, Ljava/lang/Object;->hashCode()I

    .line 5
    .line 6
    .line 7
    move-result v1

    .line 8
    goto :goto_0

    .line 9
    :cond_0
    move v1, v0

    .line 10
    :goto_0
    const v2, -0x3361d2af    # -8.293031E7f

    .line 11
    .line 12
    .line 13
    mul-int/2addr v1, v2

    .line 14
    shl-int/lit8 v2, v1, 0x10

    .line 15
    .line 16
    xor-int/2addr v1, v2

    .line 17
    and-int/lit8 v2, v1, 0x7f

    .line 18
    .line 19
    iget v3, p0, Ls3;->d:I

    .line 20
    .line 21
    ushr-int/lit8 v1, v1, 0x7

    .line 22
    .line 23
    :goto_1
    and-int/2addr v1, v3

    .line 24
    iget-object v4, p0, Ls3;->a:[J

    .line 25
    .line 26
    shr-int/lit8 v5, v1, 0x3

    .line 27
    .line 28
    and-int/lit8 v6, v1, 0x7

    .line 29
    .line 30
    shl-int/lit8 v6, v6, 0x3

    .line 31
    .line 32
    aget-wide v7, v4, v5

    .line 33
    .line 34
    ushr-long/2addr v7, v6

    .line 35
    add-int/lit8 v5, v5, 0x1

    .line 36
    .line 37
    aget-wide v9, v4, v5

    .line 38
    .line 39
    rsub-int/lit8 v4, v6, 0x40

    .line 40
    .line 41
    shl-long/2addr v9, v4

    .line 42
    int-to-long v4, v6

    .line 43
    neg-long v4, v4

    .line 44
    const/16 v6, 0x3f

    .line 45
    .line 46
    shr-long/2addr v4, v6

    .line 47
    and-long/2addr v9, v4

    .line 48
    or-long/2addr v7, v9

    .line 49
    int-to-long v4, v2

    .line 50
    const-wide v9, 0x101010101010101L

    .line 51
    .line 52
    .line 53
    .line 54
    .line 55
    mul-long/2addr v4, v9

    .line 56
    xor-long/2addr v4, v7

    .line 57
    sub-long v9, v4, v9

    .line 58
    .line 59
    not-long v4, v4

    .line 60
    and-long/2addr v9, v4

    .line 61
    const-wide v4, -0x7f7f7f7f7f7f7f80L    # -2.937446524422997E-306

    .line 62
    .line 63
    .line 64
    .line 65
    .line 66
    and-long/2addr v9, v4

    .line 67
    :goto_2
    const-wide/16 v11, 0x0

    .line 68
    .line 69
    cmp-long v6, v9, v11

    .line 70
    .line 71
    if-eqz v6, :cond_1

    .line 72
    .line 73
    invoke-static {v9, v10}, Ljava/lang/Long;->numberOfTrailingZeros(J)I

    .line 74
    .line 75
    .line 76
    move-result v6

    .line 77
    shr-int/lit8 v6, v6, 0x3

    .line 78
    .line 79
    add-int/2addr v6, v1

    .line 80
    and-int/2addr v6, v3

    .line 81
    iget-object v11, p0, Ls3;->b:[Ljava/lang/Object;

    .line 82
    .line 83
    aget-object v11, v11, v6

    .line 84
    .line 85
    invoke-static {v11, p1}, Lm2;->a(Ljava/lang/Object;Ljava/lang/Object;)Z

    .line 86
    .line 87
    .line 88
    move-result v11

    .line 89
    if-nez v11, :cond_2

    .line 90
    .line 91
    const-wide/16 v11, 0x1

    .line 92
    .line 93
    sub-long v11, v9, v11

    .line 94
    .line 95
    and-long/2addr v9, v11

    .line 96
    goto :goto_2

    .line 97
    :cond_1
    not-long v9, v7

    .line 98
    const/4 v6, 0x6

    .line 99
    shl-long/2addr v9, v6

    .line 100
    and-long/2addr v7, v9

    .line 101
    and-long/2addr v7, v4

    .line 102
    cmp-long v4, v7, v11

    .line 103
    .line 104
    if-eqz v4, :cond_4

    .line 105
    .line 106
    const/4 v6, -0x1

    .line 107
    :cond_2
    if-ltz v6, :cond_3

    .line 108
    .line 109
    iget-object p0, p0, Ls3;->c:[Ljava/lang/Object;

    .line 110
    .line 111
    aget-object p0, p0, v6

    .line 112
    .line 113
    return-object p0

    .line 114
    :cond_3
    const/4 p0, 0x0

    .line 115
    return-object p0

    .line 116
    :cond_4
    add-int/lit8 v0, v0, 0x8

    .line 117
    .line 118
    add-int/2addr v1, v0

    .line 119
    goto :goto_1
.end method

.method public final e(I)V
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
    iput p1, p0, Ls3;->d:I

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
    iput-object v0, p0, Ls3;->a:[J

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
    iget v0, p0, Ls3;->d:I

    .line 51
    .line 52
    invoke-static {v0}, Ly5;->c(I)I

    .line 53
    .line 54
    .line 55
    move-result v0

    .line 56
    iget v1, p0, Ls3;->e:I

    .line 57
    .line 58
    sub-int/2addr v0, v1

    .line 59
    iput v0, p0, Ls3;->f:I

    .line 60
    .line 61
    new-array v0, p1, [Ljava/lang/Object;

    .line 62
    .line 63
    iput-object v0, p0, Ls3;->b:[Ljava/lang/Object;

    .line 64
    .line 65
    new-array p1, p1, [Ljava/lang/Object;

    .line 66
    .line 67
    iput-object p1, p0, Ls3;->c:[Ljava/lang/Object;

    .line 68
    .line 69
    return-void
.end method

.method public final equals(Ljava/lang/Object;)Z
    .registers 19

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
    instance-of v3, v1, Ls3;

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
    check-cast v1, Ls3;

    .line 16
    .line 17
    iget v3, v1, Ls3;->e:I

    .line 18
    .line 19
    iget v5, v0, Ls3;->e:I

    .line 20
    .line 21
    if-eq v3, v5, :cond_2

    .line 22
    .line 23
    return v4

    .line 24
    :cond_2
    iget-object v3, v0, Ls3;->b:[Ljava/lang/Object;

    .line 25
    .line 26
    iget-object v5, v0, Ls3;->c:[Ljava/lang/Object;

    .line 27
    .line 28
    iget-object v0, v0, Ls3;->a:[J

    .line 29
    .line 30
    array-length v6, v0

    .line 31
    add-int/lit8 v6, v6, -0x2

    .line 32
    .line 33
    if-ltz v6, :cond_8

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
    const-wide v12, -0x7f7f7f7f7f7f7f80L    # -2.937446524422997E-306

    .line 43
    .line 44
    .line 45
    .line 46
    .line 47
    and-long/2addr v10, v12

    .line 48
    cmp-long v10, v10, v12

    .line 49
    .line 50
    if-eqz v10, :cond_7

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
    move v12, v4

    .line 62
    :goto_1
    if-ge v12, v10, :cond_6

    .line 63
    .line 64
    const-wide/16 v13, 0xff

    .line 65
    .line 66
    and-long/2addr v13, v8

    .line 67
    const-wide/16 v15, 0x80

    .line 68
    .line 69
    cmp-long v13, v13, v15

    .line 70
    .line 71
    if-gez v13, :cond_5

    .line 72
    .line 73
    shl-int/lit8 v13, v7, 0x3

    .line 74
    .line 75
    add-int/2addr v13, v12

    .line 76
    aget-object v14, v3, v13

    .line 77
    .line 78
    aget-object v13, v5, v13

    .line 79
    .line 80
    if-nez v13, :cond_4

    .line 81
    .line 82
    invoke-virtual {v1, v14}, Ls3;->d(Ljava/lang/Object;)Ljava/lang/Object;

    .line 83
    .line 84
    .line 85
    move-result-object v13

    .line 86
    if-nez v13, :cond_3

    .line 87
    .line 88
    invoke-virtual {v1, v14}, Ls3;->a(Ljava/lang/Object;)Z

    .line 89
    .line 90
    .line 91
    move-result v13

    .line 92
    if-nez v13, :cond_5

    .line 93
    .line 94
    :cond_3
    return v4

    .line 95
    :cond_4
    invoke-virtual {v1, v14}, Ls3;->d(Ljava/lang/Object;)Ljava/lang/Object;

    .line 96
    .line 97
    .line 98
    move-result-object v14

    .line 99
    invoke-virtual {v13, v14}, Ljava/lang/Object;->equals(Ljava/lang/Object;)Z

    .line 100
    .line 101
    .line 102
    move-result v13

    .line 103
    if-nez v13, :cond_5

    .line 104
    .line 105
    return v4

    .line 106
    :cond_5
    shr-long/2addr v8, v11

    .line 107
    add-int/lit8 v12, v12, 0x1

    .line 108
    .line 109
    goto :goto_1

    .line 110
    :cond_6
    if-ne v10, v11, :cond_8

    .line 111
    .line 112
    :cond_7
    if-eq v7, v6, :cond_8

    .line 113
    .line 114
    add-int/lit8 v7, v7, 0x1

    .line 115
    .line 116
    goto :goto_0

    .line 117
    :cond_8
    return v2
.end method

.method public final f(Ljava/lang/Object;)V
    .registers 15

    .line 1
    const/4 v0, 0x0

    .line 2
    if-eqz p1, :cond_0

    .line 3
    .line 4
    invoke-virtual {p1}, Ljava/lang/Object;->hashCode()I

    .line 5
    .line 6
    .line 7
    move-result v1

    .line 8
    goto :goto_0

    .line 9
    :cond_0
    move v1, v0

    .line 10
    :goto_0
    const v2, -0x3361d2af    # -8.293031E7f

    .line 11
    .line 12
    .line 13
    mul-int/2addr v1, v2

    .line 14
    shl-int/lit8 v2, v1, 0x10

    .line 15
    .line 16
    xor-int/2addr v1, v2

    .line 17
    and-int/lit8 v2, v1, 0x7f

    .line 18
    .line 19
    iget v3, p0, Ls3;->d:I

    .line 20
    .line 21
    ushr-int/lit8 v1, v1, 0x7

    .line 22
    .line 23
    :goto_1
    and-int/2addr v1, v3

    .line 24
    iget-object v4, p0, Ls3;->a:[J

    .line 25
    .line 26
    shr-int/lit8 v5, v1, 0x3

    .line 27
    .line 28
    and-int/lit8 v6, v1, 0x7

    .line 29
    .line 30
    shl-int/lit8 v6, v6, 0x3

    .line 31
    .line 32
    aget-wide v7, v4, v5

    .line 33
    .line 34
    ushr-long/2addr v7, v6

    .line 35
    add-int/lit8 v5, v5, 0x1

    .line 36
    .line 37
    aget-wide v9, v4, v5

    .line 38
    .line 39
    rsub-int/lit8 v4, v6, 0x40

    .line 40
    .line 41
    shl-long/2addr v9, v4

    .line 42
    int-to-long v4, v6

    .line 43
    neg-long v4, v4

    .line 44
    const/16 v6, 0x3f

    .line 45
    .line 46
    shr-long/2addr v4, v6

    .line 47
    and-long/2addr v9, v4

    .line 48
    or-long/2addr v7, v9

    .line 49
    int-to-long v4, v2

    .line 50
    const-wide v9, 0x101010101010101L

    .line 51
    .line 52
    .line 53
    .line 54
    .line 55
    mul-long/2addr v4, v9

    .line 56
    xor-long/2addr v4, v7

    .line 57
    sub-long v9, v4, v9

    .line 58
    .line 59
    not-long v4, v4

    .line 60
    and-long/2addr v9, v4

    .line 61
    const-wide v4, -0x7f7f7f7f7f7f7f80L    # -2.937446524422997E-306

    .line 62
    .line 63
    .line 64
    .line 65
    .line 66
    and-long/2addr v9, v4

    .line 67
    :goto_2
    const-wide/16 v11, 0x0

    .line 68
    .line 69
    cmp-long v6, v9, v11

    .line 70
    .line 71
    if-eqz v6, :cond_1

    .line 72
    .line 73
    invoke-static {v9, v10}, Ljava/lang/Long;->numberOfTrailingZeros(J)I

    .line 74
    .line 75
    .line 76
    move-result v6

    .line 77
    shr-int/lit8 v6, v6, 0x3

    .line 78
    .line 79
    add-int/2addr v6, v1

    .line 80
    and-int/2addr v6, v3

    .line 81
    iget-object v11, p0, Ls3;->b:[Ljava/lang/Object;

    .line 82
    .line 83
    aget-object v11, v11, v6

    .line 84
    .line 85
    invoke-static {v11, p1}, Lm2;->a(Ljava/lang/Object;Ljava/lang/Object;)Z

    .line 86
    .line 87
    .line 88
    move-result v11

    .line 89
    if-nez v11, :cond_2

    .line 90
    .line 91
    const-wide/16 v11, 0x1

    .line 92
    .line 93
    sub-long v11, v9, v11

    .line 94
    .line 95
    and-long/2addr v9, v11

    .line 96
    goto :goto_2

    .line 97
    :cond_1
    not-long v9, v7

    .line 98
    const/4 v6, 0x6

    .line 99
    shl-long/2addr v9, v6

    .line 100
    and-long/2addr v7, v9

    .line 101
    and-long/2addr v7, v4

    .line 102
    cmp-long v4, v7, v11

    .line 103
    .line 104
    if-eqz v4, :cond_4

    .line 105
    .line 106
    const/4 v6, -0x1

    .line 107
    :cond_2
    if-ltz v6, :cond_3

    .line 108
    .line 109
    invoke-virtual {p0, v6}, Ls3;->g(I)Ljava/lang/Object;

    .line 110
    .line 111
    .line 112
    :cond_3
    return-void

    .line 113
    :cond_4
    add-int/lit8 v0, v0, 0x8

    .line 114
    .line 115
    add-int/2addr v1, v0

    .line 116
    goto :goto_1
.end method

.method public final g(I)Ljava/lang/Object;
    .registers 10

    .line 1
    iget v0, p0, Ls3;->e:I

    .line 2
    .line 3
    add-int/lit8 v0, v0, -0x1

    .line 4
    .line 5
    iput v0, p0, Ls3;->e:I

    .line 6
    .line 7
    iget-object v0, p0, Ls3;->a:[J

    .line 8
    .line 9
    iget v1, p0, Ls3;->d:I

    .line 10
    .line 11
    shr-int/lit8 v2, p1, 0x3

    .line 12
    .line 13
    and-int/lit8 v3, p1, 0x7

    .line 14
    .line 15
    shl-int/lit8 v3, v3, 0x3

    .line 16
    .line 17
    aget-wide v4, v0, v2

    .line 18
    .line 19
    const-wide/16 v6, 0xff

    .line 20
    .line 21
    shl-long/2addr v6, v3

    .line 22
    not-long v6, v6

    .line 23
    and-long/2addr v4, v6

    .line 24
    const-wide/16 v6, 0xfe

    .line 25
    .line 26
    shl-long/2addr v6, v3

    .line 27
    or-long/2addr v4, v6

    .line 28
    aput-wide v4, v0, v2

    .line 29
    .line 30
    add-int/lit8 v2, p1, -0x7

    .line 31
    .line 32
    and-int/2addr v2, v1

    .line 33
    and-int/lit8 v1, v1, 0x7

    .line 34
    .line 35
    add-int/2addr v2, v1

    .line 36
    shr-int/lit8 v2, v2, 0x3

    .line 37
    .line 38
    aput-wide v4, v0, v2

    .line 39
    .line 40
    iget-object v0, p0, Ls3;->b:[Ljava/lang/Object;

    .line 41
    .line 42
    const/4 v1, 0x0

    .line 43
    aput-object v1, v0, p1

    .line 44
    .line 45
    iget-object p0, p0, Ls3;->c:[Ljava/lang/Object;

    .line 46
    .line 47
    aget-object v0, p0, p1

    .line 48
    .line 49
    aput-object v1, p0, p1

    .line 50
    .line 51
    return-object v0
.end method

.method public final hashCode()I
    .registers 16

    .line 1
    iget-object v0, p0, Ls3;->b:[Ljava/lang/Object;

    .line 2
    .line 3
    iget-object v1, p0, Ls3;->c:[Ljava/lang/Object;

    .line 4
    .line 5
    iget-object p0, p0, Ls3;->a:[J

    .line 6
    .line 7
    array-length v2, p0

    .line 8
    add-int/lit8 v2, v2, -0x2

    .line 9
    .line 10
    const/4 v3, 0x0

    .line 11
    if-ltz v2, :cond_6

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
    if-eqz v8, :cond_4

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
    if-ge v10, v8, :cond_3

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
    if-gez v11, :cond_2

    .line 51
    .line 52
    shl-int/lit8 v11, v4, 0x3

    .line 53
    .line 54
    add-int/2addr v11, v10

    .line 55
    aget-object v12, v0, v11

    .line 56
    .line 57
    aget-object v11, v1, v11

    .line 58
    .line 59
    if-eqz v12, :cond_0

    .line 60
    .line 61
    invoke-virtual {v12}, Ljava/lang/Object;->hashCode()I

    .line 62
    .line 63
    .line 64
    move-result v12

    .line 65
    goto :goto_2

    .line 66
    :cond_0
    move v12, v3

    .line 67
    :goto_2
    if-eqz v11, :cond_1

    .line 68
    .line 69
    invoke-virtual {v11}, Ljava/lang/Object;->hashCode()I

    .line 70
    .line 71
    .line 72
    move-result v11

    .line 73
    goto :goto_3

    .line 74
    :cond_1
    move v11, v3

    .line 75
    :goto_3
    xor-int/2addr v12, v11

    .line 76
    add-int/2addr v5, v12

    .line 77
    :cond_2
    shr-long/2addr v6, v9

    .line 78
    add-int/lit8 v10, v10, 0x1

    .line 79
    .line 80
    goto :goto_1

    .line 81
    :cond_3
    if-eq v8, v9, :cond_4

    .line 82
    .line 83
    return v5

    .line 84
    :cond_4
    if-eq v4, v2, :cond_5

    .line 85
    .line 86
    add-int/lit8 v4, v4, 0x1

    .line 87
    .line 88
    goto :goto_0

    .line 89
    :cond_5
    return v5

    .line 90
    :cond_6
    return v3
.end method

.method public final toString()Ljava/lang/String;
    .registers 19

    .line 1
    move-object/from16 v0, p0

    .line 2
    .line 3
    iget v1, v0, Ls3;->e:I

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
    iget-object v2, v0, Ls3;->b:[Ljava/lang/Object;

    .line 18
    .line 19
    iget-object v3, v0, Ls3;->c:[Ljava/lang/Object;

    .line 20
    .line 21
    iget-object v4, v0, Ls3;->a:[J

    .line 22
    .line 23
    array-length v5, v4

    .line 24
    add-int/lit8 v5, v5, -0x2

    .line 25
    .line 26
    if-ltz v5, :cond_6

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
    if-eqz v11, :cond_5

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
    if-ge v13, v11, :cond_4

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
    if-gez v14, :cond_3

    .line 67
    .line 68
    shl-int/lit8 v14, v7, 0x3

    .line 69
    .line 70
    add-int/2addr v14, v13

    .line 71
    aget-object v15, v2, v14

    .line 72
    .line 73
    aget-object v14, v3, v14

    .line 74
    .line 75
    const-string v16, "(this)"

    .line 76
    .line 77
    if-ne v15, v0, :cond_1

    .line 78
    .line 79
    move-object/from16 v15, v16

    .line 80
    .line 81
    :cond_1
    invoke-virtual {v1, v15}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 82
    .line 83
    .line 84
    const-string v15, "="

    .line 85
    .line 86
    invoke-virtual {v1, v15}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 87
    .line 88
    .line 89
    if-ne v14, v0, :cond_2

    .line 90
    .line 91
    move-object/from16 v14, v16

    .line 92
    .line 93
    :cond_2
    invoke-virtual {v1, v14}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 94
    .line 95
    .line 96
    add-int/lit8 v8, v8, 0x1

    .line 97
    .line 98
    iget v14, v0, Ls3;->e:I

    .line 99
    .line 100
    if-ge v8, v14, :cond_3

    .line 101
    .line 102
    const-string v14, ", "

    .line 103
    .line 104
    invoke-virtual {v1, v14}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 105
    .line 106
    .line 107
    :cond_3
    shr-long/2addr v9, v12

    .line 108
    add-int/lit8 v13, v13, 0x1

    .line 109
    .line 110
    goto :goto_1

    .line 111
    :cond_4
    if-ne v11, v12, :cond_6

    .line 112
    .line 113
    :cond_5
    if-eq v7, v5, :cond_6

    .line 114
    .line 115
    add-int/lit8 v7, v7, 0x1

    .line 116
    .line 117
    goto :goto_0

    .line 118
    :cond_6
    const/16 v0, 0x7d

    .line 119
    .line 120
    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;

    .line 121
    .line 122
    .line 123
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 124
    .line 125
    .line 126
    move-result-object v0

    .line 127
    return-object v0
.end method
